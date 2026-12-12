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
    let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
    if !(len.is_finite() && len > 0.0) {
        return (0.0, 0.0);
    }
    (-dir.1 / len * half, dir.0 / len * half)
}

fn unit(dir: Pt) -> Option<Pt> {
    let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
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
    let mut sum = 0.0f32;
    for i in 0..points.len() {
        let (x1, y1) = points[i];
        let (x2, y2) = points[(i + 1) % points.len()];
        sum += x1 * y2 - x2 * y1;
    }
    sum / 2.0
}

/// Arc points from unit-ish normal `from` to `to` around
/// `center` at radius `half`, rotating by the signed shortest
/// angle (endpoints excluded — callers add them).
fn arc_points(center: Pt, from: Pt, to: Pt, half: f32) -> Vec<Pt> {
    let a0 = from.1.atan2(from.0);
    let a1 = to.1.atan2(to.0);
    let mut delta = a1 - a0;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    let steps = ((delta.abs() / (std::f32::consts::FRAC_PI_8)).ceil() as usize).clamp(1, 24);
    (1..steps)
        .map(|i| {
            let angle = a0 + delta * (i as f32 / steps as f32);
            (center.0 + half * angle.cos(), center.1 + half * angle.sin())
        })
        .collect()
}

/// Semicircle cap polygon points from `+perp` around the
/// outward direction to `-perp` (endpoints included).
fn cap_arc(center: Pt, outward: Pt, half: f32) -> Vec<Pt> {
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
    let steps = ((total.abs() / (std::f32::consts::FRAC_PI_8)).ceil() as usize).clamp(2, 24);
    (0..=steps)
        .map(|i| {
            let angle = a0 + total * (i as f32 / steps as f32);
            (center.0 + half * angle.cos(), center.1 + half * angle.sin())
        })
        .collect()
}

/// Builds filled outline polygons for stroked contours.
/// `width` is in physical pixels; see module docs.
pub(super) fn stroke_outlines(
    contours: &[FlatContour],
    width: f32,
    cap: StrokeCap,
    join: StrokeJoin,
    miter_limit: f32,
) -> Vec<FlatContour> {
    if !(width.is_finite() && width > 0.0) {
        return Vec::new();
    }
    let half = width / 2.0;
    let limit = if miter_limit.is_finite() {
        miter_limit.max(1.0)
    } else {
        1.0
    };
    let mut outlines: Vec<FlatContour> = Vec::new();

    for contour in contours {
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
            outlines.push(FlatContour {
                points: vec![add(a, n), add(b, n), sub(b, n), sub(a, n)],
                closed: true,
            });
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
            let cross = d1.0 * d2.1 - d1.1 * d2.0;
            if cross.abs() < 1e-9 {
                continue; // straight through or exact reversal
            }
            // Outer side: cross > 0 turns clockwise (y-down), the
            // convex side is the right (-perp) side; and conversely.
            let outer_sign: f32 = if cross > 0.0 { -1.0 } else { 1.0 };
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
                    polygon.extend(arc_points(v, n1o, n2o, half));
                    polygon.push(outer2);
                }
                StrokeJoin::Miter => {
                    let miter = line_intersect(outer1, d1, outer2, d2);
                    let use_miter = miter.is_some_and(|m| {
                        let ratio = (sub(m, v).0.powi(2) + sub(m, v).1.powi(2)).sqrt() / half;
                        ratio.is_finite() && ratio <= limit
                    });
                    if use_miter {
                        polygon.push(miter.unwrap());
                    }
                    polygon.push(outer2);
                }
            }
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
                outlines.push(FlatContour {
                    points: cap_arc(end, outward, half),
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
    outlines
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
}
