//! Stroke-to-outline conversion.
//!
//! A flattened contour becomes filled outline polygons:
//! one quad per segment, one join polygon per interior
//! vertex (miter/round/bevel on the outer side, sharp
//! intersection on the inner side) and caps at open ends
//! (butt = nothing extra, round = semicircle fan, square =
//! segment extended by half the width). Every piece is
//! normalized to the same winding sign afterwards, so the
//! union mask in `scanline` composites translucent strokes
//! exactly once per pixel (no double blending at joins).
//!
//! Width semantics: `width` is already in physical pixels
//! (logical width × density × transform scale, computed by
//! the caller). Round joins use arc steps of at most π/8.

use crate::core::{StrokeCap, StrokeJoin};

use super::curves::FlatContour;

type Pt = (f32, f32);

fn sub(a: Pt, b: Pt) -> Pt {
    (a.0 - b.0, a.1 - b.1)
}

fn add(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}

fn mul(a: Pt, t: f32) -> Pt {
    (a.0 * t, a.1 * t)
}

/// Unit perpendicular (rotate +90° in algebraic y-down terms):
/// `(-dy, dx)` normalized, scaled by `half`.
fn perp_offset(dir: Pt, half: f32) -> Pt {
    let len = dir.0.hypot(dir.1);
    if !(len.is_finite() && len > 0.0) {
        return (0.0, 0.0);
    }
    (-dir.1 / len * half, dir.0 / len * half)
}

fn unit(dir: Pt) -> Option<Pt> {
    let len = dir.0.hypot(dir.1);
    (len.is_finite() && len > 0.0).then(|| (dir.0 / len, dir.1 / len))
}

/// Intersection of lines `p + t*r` and `q + s*u`, if not parallel.
fn line_intersect(p: Pt, r: Pt, q: Pt, u: Pt) -> Option<Pt> {
    let cross = |a: Pt, b: Pt| a.0 * b.1 - a.1 * b.0;
    let denom = cross(r, u);
    if denom.abs() < 1e-9 || !denom.is_finite() {
        return None;
    }
    let qp = sub(q, p);
    let t = cross(qp, u) / denom;
    Some(add(p, mul(r, t)))
}

fn signed_area(points: &[Pt]) -> f32 {
    // f64 accumulation: products of large coordinates
    // overflow f32 long before the sign matters (KMF.4).
    let mut sum = 0.0f64;
    for i in 0..points.len() {
        let (x1, y1) = points[i];
        let (x2, y2) = points[(i + 1) % points.len()];
        sum += f64::from(x1) * f64::from(y2) - f64::from(y1) * f64::from(x2);
    }
    (sum * 0.5) as f32
}

/// Maximum steps for one arc or cap fan (KMF.4 budget).
pub(crate) const MAX_ARC_STEPS: usize = 4096;
/// Maximum total outline points per `stroke_outlines` call.
pub(crate) const MAX_OUTLINE_POINTS: usize = 1_000_000;

/// Largest angular step whose chord sagitta stays within
/// `tolerance` for `radius`: sagitta `r(1-cos(t/2)) <= tol`
/// solved stably as `4*asin(sqrt(tol/(2r)))` (KMF.4).
/// Falls back to PI/8 for degenerate inputs.
fn arc_theta_max(radius: f32, tolerance: f32) -> f64 {
    let fallback = f64::from(std::f32::consts::FRAC_PI_8);
    if radius.is_finite() && radius > 0.0 && tolerance > 0.0 {
        let ratio = (f64::from(tolerance) / (2.0 * f64::from(radius))).clamp(0.0, 1.0);
        let theta = 4.0 * ratio.sqrt().asin();
        if theta > 0.0 && theta.is_finite() {
            return theta;
        }
    }
    fallback
}

/// Checked step count for sweeping `delta_abs` at `radius`
/// within `tolerance`; the bool reports budget clamping.
fn arc_steps(delta_abs: f32, radius: f32, tolerance: f32) -> (usize, bool) {
    let theta = arc_theta_max(radius, tolerance);
    let raw = (f64::from(delta_abs) / theta).ceil();
    if raw <= 1.0 || raw.is_nan() {
        (1, false)
    } else if raw > MAX_ARC_STEPS as f64 {
        (MAX_ARC_STEPS, true)
    } else {
        (raw as usize, false)
    }
}

/// Arc points from unit-ish normal `from` to `to` around
/// `center` at radius `half`, rotating by the signed shortest
/// angle (endpoints excluded — callers add them). The step
/// count adapts to `tolerance` sagitta (KMF.4); the bool
/// reports step-budget clamping.
fn arc_points(center: Pt, from: Pt, to: Pt, half: f32, tolerance: f32) -> (Vec<Pt>, bool) {
    let a0 = from.1.atan2(from.0);
    let a1 = to.1.atan2(to.0);
    let mut delta = a1 - a0;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    let (steps, limited) = arc_steps(delta.abs(), half, tolerance);
    (
        (1..steps)
            .map(|i| {
                let angle = a0 + delta * (i as f64 / steps as f64) as f32;
                (center.0 + half * angle.cos(), center.1 + half * angle.sin())
            })
            .collect(),
        limited,
    )
}

/// Semicircle cap polygon points from `+perp` around the
/// outward direction to `-perp` (endpoints included), with
/// adaptive sagitta steps (KMF.4).
fn cap_arc(center: Pt, outward: Pt, half: f32, tolerance: f32) -> (Vec<Pt>, bool) {
    let n = perp_offset(outward, half);
    let a0 = n.1.atan2(n.0);
    let amid = outward.1.atan2(outward.0);
    let mut delta = amid - a0;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    let total = delta * 2.0;
    let (steps, limited) = arc_steps(total.abs(), half, tolerance);
    (
        (0..=steps)
            .map(|i| {
                let angle = a0 + total * (i as f64 / steps as f64) as f32;
                (center.0 + half * angle.cos(), center.1 + half * angle.sin())
            })
            .collect(),
        limited,
    )
}

/// Builds filled outline polygons for stroked contours.
/// `width` is in physical pixels; see module docs.
#[cfg(test)]
pub(super) fn stroke_outlines(
    contours: &[FlatContour],
    width: f32,
    cap: StrokeCap,
    join: StrokeJoin,
    miter_limit: f32,
) -> Vec<FlatContour> {
    stroke_outlines_detailed(
        contours,
        width,
        cap,
        join,
        miter_limit,
        super::curves::FLATNESS_TOLERANCE,
    )
    .0
}

/// `stroke_outlines` with an explicit arc sagitta tolerance
/// (in outline-space pixels) and budget diagnostics
/// (KMF.4): the bool reports arc-step clamping or outline
/// point-budget fallback (bevel/butt degradation), after
/// which no certified arc error bound applies.
pub(crate) fn stroke_outlines_detailed(
    contours: &[FlatContour],
    width: f32,
    cap: StrokeCap,
    join: StrokeJoin,
    miter_limit: f32,
    arc_tolerance: f32,
) -> (Vec<FlatContour>, bool) {
    if !(width.is_finite() && width > 0.0) {
        return (Vec::new(), false);
    }
    let half = width / 2.0;
    let limit = if miter_limit.is_finite() {
        miter_limit.max(1.0)
    } else {
        1.0
    };
    let mut outlines: Vec<FlatContour> = Vec::new();
    let mut total_points: usize = 0;
    let mut limited = false;

    for contour in contours {
        if total_points >= MAX_OUTLINE_POINTS {
            limited = true;
            break;
        }
        // Sanitize: finite points, consecutive duplicates removed.
        let mut points: Vec<Pt> = Vec::new();
        for &point in &contour.points {
            if point.0.is_finite()
                && point.1.is_finite()
                && points.last().is_none_or(|last| *last != point)
            {
                points.push(point);
            }
        }
        if contour.closed {
            if points.len() >= 2 && points.first() == points.last() {
                points.pop();
            }
            if points.len() < 3 {
                continue;
            }
        } else if points.len() < 2 {
            continue;
        }

        let segment_count = if contour.closed {
            points.len()
        } else {
            points.len() - 1
        };
        let seg = |i: usize| -> (Pt, Pt, Pt) {
            let a = points[i % points.len()];
            let b = points[(i + 1) % points.len()];
            let dir = unit(sub(b, a)).unwrap_or((0.0, 0.0));
            (a, b, dir)
        };

        // Segment quads (butt ends; square caps extend first/last).
        for i in 0..segment_count {
            let (mut a, mut b, dir) = seg(i);
            if dir == (0.0, 0.0) {
                continue;
            }
            if !contour.closed && cap == StrokeCap::Square {
                if i == 0 {
                    a = sub(a, mul(dir, half));
                }
                if i == segment_count - 1 {
                    b = add(b, mul(dir, half));
                }
            }
            let n = perp_offset(dir, half);
            let quad = FlatContour {
                points: vec![add(a, n), add(b, n), sub(b, n), sub(a, n)],
                closed: true,
            };
            if total_points + quad.points.len() > MAX_OUTLINE_POINTS {
                limited = true;
                break;
            }
            total_points += quad.points.len();
            outlines.push(quad);
        }

        // Joins at interior vertices.
        let vertex_range: Vec<usize> = if contour.closed {
            (0..points.len()).collect()
        } else {
            (1..points.len() - 1).collect()
        };
        for &vi in &vertex_range {
            let v = points[vi];
            let prev = points[(vi + points.len() - 1) % points.len()];
            let next = points[(vi + 1) % points.len()];
            let (Some(d1), Some(d2)) = (unit(sub(v, prev)), unit(sub(next, v))) else {
                continue;
            };
            // KMF.10A/MAT-15: exact orientation sign replaces
            // the former absolute 1e-9 cross threshold, whose
            // meaning changed with coordinate scale (a real
            // turn at 1e20 scale has |cross| ~ 1e-12 in unit
            // terms but displaces geometry by ~1e8 px).
            let orient = crate::core::orient2d_sign(
                crate::core::Point::new(prev.0, prev.1),
                crate::core::Point::new(v.0, v.1),
                crate::core::Point::new(next.0, next.1),
            );
            if orient == 0 {
                continue; // straight through or exact reversal
            }
            // Outer side: orient > 0 turns clockwise (y-down),
            // the convex side is the right (-perp) side; and
            // conversely.
            let outer_sign: f32 = if orient > 0 { -1.0 } else { 1.0 };
            let n1o = mul(perp_offset(d1, half), outer_sign);
            let n2o = mul(perp_offset(d2, half), outer_sign);
            let outer1 = add(v, n1o);
            let outer2 = add(v, n2o);
            let inner1 = sub(v, n1o);
            let inner2 = sub(v, n2o);
            let inner = line_intersect(inner1, d1, inner2, d2)
                .unwrap_or_else(|| mul(add(inner1, inner2), 0.5));

            let mut polygon: Vec<Pt> = vec![inner, outer1];
            match join {
                StrokeJoin::Bevel => polygon.push(outer2),
                StrokeJoin::Round => {
                    let (arc, arc_limited) = arc_points(v, n1o, n2o, half, arc_tolerance);
                    limited |= arc_limited;
                    polygon.extend(arc);
                    polygon.push(outer2);
                }
                StrokeJoin::Miter => {
                    let miter = line_intersect(outer1, d1, outer2, d2);
                    let use_miter = miter.is_some_and(|m| {
                        let d = sub(m, v);
                        let ratio = d.0.hypot(d.1) / half;
                        ratio.is_finite() && ratio <= limit
                    });
                    if use_miter {
                        polygon.push(miter.unwrap());
                    }
                    polygon.push(outer2);
                }
            }
            if total_points + polygon.len() > MAX_OUTLINE_POINTS {
                // Budget fallback: bevel joins need no arc
                // points; beyond the hard budget the join is
                // dropped entirely (deterministic).
                limited = true;
                if total_points + 4 <= MAX_OUTLINE_POINTS {
                    total_points += polygon.len().min(4);
                    outlines.push(FlatContour {
                        points: vec![inner, outer1, outer2],
                        closed: true,
                    });
                }
                continue;
            }
            total_points += polygon.len();
            outlines.push(FlatContour {
                points: polygon,
                closed: true,
            });
        }

        // Round caps at open ends (butt: nothing; square: quad extension above).
        if !contour.closed && cap == StrokeCap::Round {
            let first_dir = seg(0).2;
            let last_dir = seg(segment_count - 1).2;
            for (end, outward) in [
                (points[0], mul(first_dir, -1.0)),
                (*points.last().unwrap(), last_dir),
            ] {
                if outward == (0.0, 0.0) {
                    continue;
                }
                let (points, cap_limited) = cap_arc(end, outward, half, arc_tolerance);
                limited |= cap_limited;
                if total_points + points.len() > MAX_OUTLINE_POINTS {
                    // Budget fallback: butt cap (nothing extra).
                    limited = true;
                    continue;
                }
                total_points += points.len();
                outlines.push(FlatContour {
                    points,
                    closed: true,
                });
            }
        }
    }

    // Normalize winding: every piece must share the sign of the
    // first segment quad, or NonZero accumulation cancels in
    // overlaps (the dotted-curve defect from Phase 02).
    if let Some(first) = outlines.first() {
        let target = signed_area(&first.points);
        if target != 0.0 {
            for outline in &mut outlines {
                let area = signed_area(&outline.points);
                if area * target < 0.0 {
                    outline.points.reverse();
                }
            }
        }
    }
    (outlines, limited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{StrokeCap, StrokeJoin};

    fn contour(points: &[(f32, f32)], closed: bool) -> FlatContour {
        FlatContour {
            points: points.to_vec(),
            closed,
        }
    }

    fn bounds_of(outlines: &[FlatContour]) -> (f32, f32, f32, f32) {
        let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for outline in outlines {
            for &(x, y) in &outline.points {
                b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
        b
    }

    #[test]
    fn open_line_butt_cap_does_not_extend() {
        let c = [contour(&[(10.0, 10.0), (30.0, 10.0)], false)];
        let outlines = stroke_outlines(&c, 4.0, StrokeCap::Butt, StrokeJoin::Miter, 4.0);
        let (min_x, _, max_x, _) = bounds_of(&outlines);
        assert!(
            approx(min_x, 10.0) && approx(max_x, 30.0),
            "{min_x}..{max_x}"
        );
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn round_and_square_caps_extend_past_endpoints() {
        let c = [contour(&[(10.0, 10.0), (30.0, 10.0)], false)];
        let round = stroke_outlines(&c, 4.0, StrokeCap::Round, StrokeJoin::Miter, 4.0);
        let (min_x, _, max_x, _) = bounds_of(&round);
        assert!(
            approx(min_x, 8.0) && approx(max_x, 32.0),
            "round: {min_x}..{max_x}"
        );

        let square = stroke_outlines(&c, 4.0, StrokeCap::Square, StrokeJoin::Miter, 4.0);
        let (min_x, _, max_x, _) = bounds_of(&square);
        assert!(
            approx(min_x, 8.0) && approx(max_x, 32.0),
            "square: {min_x}..{max_x}"
        );
    }

    #[test]
    fn miter_corner_reaches_further_than_bevel() {
        // 90° L: the miter point sits at (32, 8) rel. vertex (30,10);
        // bevel cuts straight between (32,10) and (30,8).
        let c = [contour(&[(10.0, 10.0), (30.0, 10.0), (30.0, 30.0)], false)];
        let miter = stroke_outlines(&c, 4.0, StrokeCap::Butt, StrokeJoin::Miter, 4.0);
        let (min_x, min_y, max_x, _) = bounds_of(&miter);
        assert!(
            approx(max_x, 32.0) && approx(min_y, 8.0),
            "miter {min_x},{min_y}..{max_x}"
        );

        let bevel = stroke_outlines(&c, 4.0, StrokeCap::Butt, StrokeJoin::Bevel, 4.0);
        let (bmin_x, bmin_y, bmax_x, _) = bounds_of(&bevel);
        // Bevel bounds stay within the offset points (min_x is
        // the butt start at x=10), and it lacks the miter point.
        assert!(approx(bmax_x, 32.0) && approx(bmin_y, 8.0) && approx(bmin_x, 10.0));
        let has_point = |outlines: &[FlatContour], x: f32, y: f32| {
            outlines
                .iter()
                .flat_map(|o| o.points.iter())
                .any(|&(px, py)| approx(px, x) && approx(py, y))
        };
        assert!(has_point(&miter, 32.0, 8.0), "miter point missing");
        assert!(
            !has_point(&bevel, 32.0, 8.0),
            "bevel must not reach the miter point"
        );
    }

    #[test]
    fn sharp_angle_falls_back_to_bevel_under_miter_limit() {
        // Very sharp V: miter ratio explodes; limit 1 forces bevel,
        // whose bounds stay within the two offset points.
        let c = [contour(&[(0.0, 20.0), (20.0, 20.0), (1.0, 21.0)], false)];
        let limited = stroke_outlines(&c, 4.0, StrokeCap::Butt, StrokeJoin::Miter, 1.0);
        let generous = stroke_outlines(&c, 4.0, StrokeCap::Butt, StrokeJoin::Miter, 100.0);
        let (_, _, lx_max, _) = bounds_of(&limited);
        let (_, _, _gx_min, gx_max) = {
            let b = bounds_of(&generous);
            (b.0, b.1, b.2, b.3)
        };
        assert!(gx_max > lx_max + 1.0, "limited={lx_max} generous={gx_max}");
    }

    #[test]
    fn all_pieces_share_winding_sign() {
        // Regression guard for the Phase-02 dotted-curve defect:
        // every outline piece must have the same signed area sign.
        let c = [contour(
            &[(5.0, 20.0), (20.0, 20.0), (20.0, 5.0), (35.0, 20.0)],
            false,
        )];
        let outlines = stroke_outlines(&c, 4.0, StrokeCap::Round, StrokeJoin::Round, 4.0);
        assert!(outlines.len() > 2);
        let sign = signed_area(&outlines[0].points).signum();
        assert_ne!(sign, 0.0);
        for outline in &outlines {
            assert_eq!(signed_area(&outline.points).signum(), sign, "{outline:?}");
        }
    }

    #[test]
    fn degenerate_contours_produce_no_outlines() {
        let single = [contour(&[(1.0, 1.0)], false)];
        assert!(stroke_outlines(&single, 4.0, StrokeCap::Round, StrokeJoin::Round, 4.0).is_empty());
        let dup = [contour(&[(1.0, 1.0), (1.0, 1.0), (1.0, 1.0)], true)];
        assert!(stroke_outlines(&dup, 4.0, StrokeCap::Round, StrokeJoin::Round, 4.0).is_empty());
        let good = [contour(&[(0.0, 0.0), (10.0, 0.0)], false)];
        assert!(stroke_outlines(&good, 0.0, StrokeCap::Round, StrokeJoin::Round, 4.0).is_empty());
    }

    #[test]
    fn arc_steps_adapt_to_radius_and_tolerance() {
        // KMF.4 sagitta: r=1000, tol=0.25 ->
        // theta_max = 4*asin(sqrt(0.25/2000)) ~= 0.0447,
        // a semicircle needs >= 70 steps (fixed PI/8 gave 8).
        let c = [contour(&[(0.0, 0.0), (10.0, 0.0)], false)];
        let (outlines, limited) =
            stroke_outlines_detailed(&c, 2000.0, StrokeCap::Round, StrokeJoin::Miter, 4.0, 0.25);
        assert!(!limited);
        let cap_points = outlines.iter().map(|o| o.points.len()).max().unwrap_or(0);
        assert!(cap_points >= 70, "adaptive cap points: {cap_points}");
        // Extreme radius: step budget clamps and flags.
        let (_, limited) =
            stroke_outlines_detailed(&c, 2e12, StrokeCap::Round, StrokeJoin::Miter, 4.0, 0.25);
        assert!(limited, "step budget clamping flagged");
    }

    #[test]
    fn tiny_turn_at_huge_scale_still_joins() {
        // KMF.10A/MAT-15: a ~5e-13 rad turn at 1e20 scale
        // displaced geometry by ~5e7 px; the former absolute
        // 1e-9 cross threshold skipped the join entirely.
        // Exact orientation keeps it, so the outer join
        // polygon exists with points near the vertex offset.
        let c = [contour(&[(0.0, 0.0), (1e20, 0.0), (2e20, 1e8)], false)];
        let outlines = stroke_outlines(&c, 4.0, StrokeCap::Butt, StrokeJoin::Miter, 10.0);
        // Two segment quads + one join polygon.
        assert_eq!(outlines.len(), 3, "join polygon generated");
        let has_outer = outlines.iter().any(|o| {
            o.points
                .iter()
                .any(|&(x, y)| (x - 1e20).abs() < 3.0 && (y + 2.0).abs() < 0.01)
        });
        assert!(has_outer, "outer join point near (1e20, -2)");
    }
}
