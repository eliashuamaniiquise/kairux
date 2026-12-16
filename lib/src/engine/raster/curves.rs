//! Adaptive flattening of vector paths into polylines.
//!
//! Curves are subdivided by recursive de Casteljau splitting
//! until every control point lies within
//! `FLATNESS_TOLERANCE` physical pixels of its chord segment,
//! with a hard depth cap (`MAX_DEPTH`) and a total segment
//! budget (`MAX_TOTAL_SEGMENTS` for the default entry), so
//! degenerate or extreme inputs can never generate unbounded
//! segment counts. Non-finite points simply break the
//! affected segment (the contour keeps what remains usable).
//!
//! Error contract (KMF.4): perpendicular distance to the
//! chord *line* never exceeds the segment distance used as
//! the criterion, so when subdivision stops on tolerance the
//! curve-to-chord deviation is at most `0.5 * tol` for
//! quadratics and `0.75 * tol` for cubics (peaks of the
//! Bernstein weights `2t(1-t)` and `3t(1-t)`). This is a
//! one-sided curve-to-polyline bound per segment; a
//! symmetric Hausdorff bound is NOT claimed. When depth or
//! budget stops subdivision first, `FlattenedPath` flags it
//! and no certified bound applies to that curve.

use crate::core::{Path, PathVerb, Point, Transform2D};

/// Flatness tolerance in physical pixels.
pub(crate) const FLATNESS_TOLERANCE: f32 = 0.25;
/// Hard subdivision depth cap: at most 2^10 segments per curve.
pub(super) const MAX_DEPTH: u32 = 10;
/// Total curve-subdivision segment budget for `flatten`.
pub(crate) const MAX_TOTAL_SEGMENTS: usize = 1_000_000;

/// Detailed flattening outcome (KMF.4 diagnostics contract).
#[derive(Clone, Debug, Default)]
pub(crate) struct FlattenedPath {
    pub contours: Vec<FlatContour>,
    /// A curve stopped at `MAX_DEPTH` before tolerance.
    pub depth_limited: bool,
    /// The segment budget ran out during subdivision.
    pub budget_limited: bool,
    /// Polyline segments in the output (points past the
    /// first point of each contour).
    pub segment_count: usize,
}

#[derive(Default)]
struct SubdivBudget {
    remaining: usize,
    /// Endpoint reserves: one per curve verb, so mandatory
    /// endpoint pushes (KMF.8 §13) stay inside the total
    /// ceiling `segment_budget + curve_count` (KMF.10A §11).
    reserve: usize,
    depth_limited: bool,
    budget_limited: bool,
}

impl SubdivBudget {
    fn push(&mut self, out: &mut Vec<(f32, f32)>, point: (f32, f32)) {
        if self.remaining == 0 {
            self.budget_limited = true;
            return;
        }
        self.remaining -= 1;
        out.push(point);
    }
    fn push_reserve(&mut self, out: &mut Vec<(f32, f32)>, point: (f32, f32)) {
        if self.reserve == 0 {
            self.budget_limited = true;
            return;
        }
        self.reserve -= 1;
        out.push(point);
    }
}

/// One flattened contour in physical pixels.
#[derive(Clone, Debug, Default)]
pub(crate) struct FlatContour {
    pub(crate) points: Vec<(f32, f32)>,
    pub(crate) closed: bool,
}

fn to_physical(point: Point, transform: Transform2D, density: f32) -> (f32, f32) {
    let p = transform.map_point(point);
    (p.x * density, p.y * density)
}

fn finite(p: (f32, f32)) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

fn midpoint(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    // f64 intermediate: a naive (a+b)/2 overflows f32 for
    // very large coordinates (KMF.4 numerical stability).
    (
        ((f64::from(a.0) + f64::from(b.0)) * 0.5) as f32,
        ((f64::from(a.1) + f64::from(b.1)) * 0.5) as f32,
    )
}

/// Distance from `p` to segment `a..b` (2D, physical pixels).
/// f32 fast path below 1e15 magnitudes (products stay far
/// from overflow); f64 intermediates beyond that.
fn distance_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let max_abs =
        p.0.abs()
            .max(p.1.abs())
            .max(a.0.abs())
            .max(a.1.abs())
            .max(b.0.abs())
            .max(b.1.abs());
    if max_abs < 1e15 {
        let ab = (b.0 - a.0, b.1 - a.1);
        let len2 = ab.0 * ab.0 + ab.1 * ab.1;
        if len2 <= 0.0 {
            return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
        }
        let t = (((p.0 - a.0) * ab.0 + (p.1 - a.1) * ab.1) / len2).clamp(0.0, 1.0);
        let proj = (a.0 + ab.0 * t, a.1 + ab.1 * t);
        ((p.0 - proj.0).powi(2) + (p.1 - proj.1).powi(2)).sqrt()
    } else {
        let (px, py) = (f64::from(p.0), f64::from(p.1));
        let (ax, ay) = (f64::from(a.0), f64::from(a.1));
        let abx = f64::from(b.0) - ax;
        let aby = f64::from(b.1) - ay;
        let len2 = abx * abx + aby * aby;
        if len2 <= 0.0 {
            return ((px - ax) * (px - ax) + (py - ay) * (py - ay)).sqrt() as f32;
        }
        let t = (((px - ax) * abx + (py - ay) * aby) / len2).clamp(0.0, 1.0);
        let projx = ax + abx * t;
        let projy = ay + aby * t;
        (((px - projx) * (px - projx) + (py - projy) * (py - projy)).sqrt()) as f32
    }
}

fn flatten_quad(
    out: &mut Vec<(f32, f32)>,
    p0: (f32, f32),
    c: (f32, f32),
    p1: (f32, f32),
    depth: u32,
    budget: &mut SubdivBudget,
) {
    let flat = distance_to_segment(c, p0, p1) <= FLATNESS_TOLERANCE;
    if flat || depth >= MAX_DEPTH {
        if !flat {
            budget.depth_limited = true;
        }
        budget.push(out, p1);
        return;
    }
    let m01 = midpoint(p0, c);
    let m12 = midpoint(c, p1);
    let mid = midpoint(m01, m12);
    flatten_quad(out, p0, m01, mid, depth + 1, budget);
    flatten_quad(out, mid, m12, p1, depth + 1, budget);
}

fn flatten_cubic(
    out: &mut Vec<(f32, f32)>,
    p0: (f32, f32),
    c1: (f32, f32),
    c2: (f32, f32),
    p1: (f32, f32),
    depth: u32,
    budget: &mut SubdivBudget,
) {
    let flat = distance_to_segment(c1, p0, p1) <= FLATNESS_TOLERANCE
        && distance_to_segment(c2, p0, p1) <= FLATNESS_TOLERANCE;
    if flat || depth >= MAX_DEPTH {
        if !flat {
            budget.depth_limited = true;
        }
        budget.push(out, p1);
        return;
    }
    let m01 = midpoint(p0, c1);
    let m12 = midpoint(c1, c2);
    let m23 = midpoint(c2, p1);
    let m012 = midpoint(m01, m12);
    let m123 = midpoint(m12, m23);
    let mid = midpoint(m012, m123);
    flatten_cubic(out, p0, m01, m012, mid, depth + 1, budget);
    flatten_cubic(out, mid, m123, m23, p1, depth + 1, budget);
}

/// Flattens `path` under `transform` at `density` into physical
/// polylines. Fill closes open contours implicitly (standard
/// scanline semantics); `closed` only matters for stroking.
pub(crate) fn flatten(path: &Path, transform: Transform2D, density: f32) -> Vec<FlatContour> {
    flatten_detailed(path, transform, density, MAX_TOTAL_SEGMENTS).contours
}

/// `flatten` with an explicit curve-subdivision segment budget
/// and termination diagnostics (KMF.4). Authored line segments
/// are never budgeted away; only subdivision points are.
pub(crate) fn flatten_detailed(
    path: &Path,
    transform: Transform2D,
    density: f32,
    segment_budget: usize,
) -> FlattenedPath {
    // Endpoint reserves: one per curve verb in this path.
    let curve_count = path
        .verbs()
        .iter()
        .filter(|v| matches!(v, PathVerb::QuadTo { .. } | PathVerb::CubicTo { .. }))
        .count();
    let mut budget = SubdivBudget {
        remaining: segment_budget,
        reserve: curve_count,
        depth_limited: false,
        budget_limited: false,
    };
    let mut contours: Vec<FlatContour> = Vec::new();
    let mut current: Option<FlatContour> = None;
    let mut pen: Option<(f32, f32)> = None;
    let mut start: Option<(f32, f32)> = None;

    let finish =
        |contours: &mut Vec<FlatContour>, current: &mut Option<FlatContour>, closed: bool| {
            if let Some(mut contour) = current.take()
                && contour.points.len() >= 2
            {
                // A Close verb may already have marked it closed.
                contour.closed = closed || contour.closed;
                contours.push(contour);
            }
        };

    for verb in path.verbs() {
        match verb {
            PathVerb::MoveTo(p) => {
                finish(&mut contours, &mut current, false);
                let point = to_physical(*p, transform, density);
                pen = finite(point).then_some(point);
                start = pen;
                current = pen.map(|point| FlatContour {
                    points: vec![point],
                    closed: false,
                });
            }
            PathVerb::LineTo(p) => {
                let Some(from) = pen else { continue };
                let point = to_physical(*p, transform, density);
                if !finite(point) || !finite(from) {
                    continue;
                }
                if let Some(contour) = &mut current {
                    contour.points.push(point);
                }
                pen = Some(point);
            }
            PathVerb::QuadTo { control, end } => {
                let Some(from) = pen else { continue };
                let c = to_physical(*control, transform, density);
                let point = to_physical(*end, transform, density);
                if !finite(c) || !finite(point) || !finite(from) {
                    continue;
                }
                if let Some(contour) = &mut current {
                    flatten_quad(&mut contour.points, from, c, point, 0, &mut budget);
                    // KMF.8 §13: budget exhaustion must never
                    // drop a curve endpoint — contours stay
                    // complete (coarse), never silently open.
                    if contour.points.last() != Some(&point) {
                        budget.push_reserve(&mut contour.points, point);
                    }
                }
                pen = Some(point);
            }
            PathVerb::CubicTo {
                control1,
                control2,
                end,
            } => {
                let Some(from) = pen else { continue };
                let c1 = to_physical(*control1, transform, density);
                let c2 = to_physical(*control2, transform, density);
                let point = to_physical(*end, transform, density);
                if !finite(c1) || !finite(c2) || !finite(point) || !finite(from) {
                    continue;
                }
                if let Some(contour) = &mut current {
                    flatten_cubic(&mut contour.points, from, c1, c2, point, 0, &mut budget);
                    if contour.points.last() != Some(&point) {
                        budget.push_reserve(&mut contour.points, point);
                    }
                }
                pen = Some(point);
            }
            PathVerb::Close => {
                if let (Some(contour), Some(start_point)) = (&mut current, start) {
                    contour.closed = true;
                    if contour
                        .points
                        .last()
                        .is_some_and(|last| *last != start_point)
                    {
                        contour.points.push(start_point);
                    }
                    pen = Some(start_point);
                }
            }
        }
    }
    finish(&mut contours, &mut current, false);
    let segment_count: usize = contours
        .iter()
        .map(|c| c.points.len().saturating_sub(1))
        .sum();
    FlattenedPath {
        contours,
        depth_limited: budget.depth_limited,
        budget_limited: budget.budget_limited,
        segment_count,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Path;

    #[test]
    fn line_contour_flattens_without_subdivision() {
        let mut path = Path::new();
        path.move_to(Point::new(0.0, 0.0));
        path.line_to(Point::new(10.0, 0.0));
        path.line_to(Point::new(10.0, 10.0));
        path.close();
        let contours = flatten(&path, Transform2D::IDENTITY, 1.0);
        assert_eq!(contours.len(), 1);
        assert!(contours[0].closed);
        assert_eq!(contours[0].points.len(), 4);
    }

    #[test]
    fn cubic_subdivision_is_bounded_and_approximates() {
        let mut path = Path::new();
        path.move_to(Point::new(0.0, 0.0));
        path.cubic_to(
            Point::new(0.0, 1000.0),
            Point::new(1000.0, -1000.0),
            Point::new(1000.0, 0.0),
        );
        let contours = flatten(&path, Transform2D::IDENTITY, 1.0);
        assert_eq!(contours.len(), 1);
        let n = contours[0].points.len();
        assert!(n > 3 && n <= (1 << MAX_DEPTH) + 1, "segmentos: {n}");
        // Endpoints survive flattening exactly.
        assert_eq!(contours[0].points[0], (0.0, 0.0));
        assert_eq!(*contours[0].points.last().unwrap(), (1000.0, 0.0));
    }

    #[test]
    fn degenerate_curve_stays_bounded() {
        // All control points collapsed: flatness is immediate.
        let mut path = Path::new();
        path.move_to(Point::new(5.0, 5.0));
        path.cubic_to(
            Point::new(5.0, 5.0),
            Point::new(5.0, 5.0),
            Point::new(5.0, 5.0),
        );
        let contours = flatten(&path, Transform2D::IDENTITY, 2.0);
        assert_eq!(contours[0].points.len(), 2);
        assert_eq!(contours[0].points[1], (10.0, 10.0));
    }

    #[test]
    fn non_finite_segments_are_skipped() {
        let mut path = Path::new();
        path.move_to(Point::new(0.0, 0.0));
        path.line_to(Point::new(f32::INFINITY, 0.0));
        path.line_to(Point::new(10.0, 10.0));
        let contours = flatten(&path, Transform2D::IDENTITY, 1.0);
        // Only finite segments survive: start + final point.
        assert_eq!(contours.len(), 1);
        assert!(contours[0].points.iter().all(|p| finite(*p)));
    }

    fn dist_point_segments(p: (f64, f64), pts: &[(f32, f32)]) -> f64 {
        let mut best = f64::INFINITY;
        for w in pts.windows(2) {
            let a = (f64::from(w[0].0), f64::from(w[0].1));
            let b = (f64::from(w[1].0), f64::from(w[1].1));
            let ab = (b.0 - a.0, b.1 - a.1);
            let len2 = ab.0 * ab.0 + ab.1 * ab.1;
            let t = if len2 > 0.0 {
                (((p.0 - a.0) * ab.0 + (p.1 - a.1) * ab.1) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let d = ((p.0 - (a.0 + ab.0 * t)).powi(2) + (p.1 - (a.1 + ab.1 * t)).powi(2)).sqrt();
            best = best.min(d);
        }
        best
    }

    #[test]
    fn measured_deviation_within_documented_bounds() {
        // KMF.4: sampled curve-to-polyline deviation must
        // honor the one-sided bounds (quad 0.5*tol, cubic
        // 0.75*tol) whenever tolerance stopped subdivision.
        let tol = f64::from(FLATNESS_TOLERANCE);
        let mut quad = Path::new();
        quad.move_to(Point::new(0.0, 0.0));
        quad.quad_to(Point::new(50.0, 100.0), Point::new(200.0, 0.0));
        let flat = flatten_detailed(&quad, Transform2D::IDENTITY, 1.0, MAX_TOTAL_SEGMENTS);
        assert!(!flat.depth_limited && !flat.budget_limited);
        let pts = &flat.contours[0].points;
        let mut worst = 0.0f64;
        for i in 0..=2000 {
            let t = i as f64 / 2000.0;
            let x = 2.0 * (1.0 - t) * t * 50.0 + t * t * 200.0;
            let y = 2.0 * (1.0 - t) * t * 100.0;
            worst = worst.max(dist_point_segments((x, y), pts));
        }
        assert!(worst <= 0.5 * tol + 1e-4, "quad deviation {worst}");

        let mut cubic = Path::new();
        cubic.move_to(Point::new(0.0, 0.0));
        cubic.cubic_to(
            Point::new(30.0, 150.0),
            Point::new(170.0, -80.0),
            Point::new(200.0, 20.0),
        );
        let flat = flatten_detailed(&cubic, Transform2D::IDENTITY, 1.0, MAX_TOTAL_SEGMENTS);
        assert!(!flat.depth_limited && !flat.budget_limited);
        let pts = &flat.contours[0].points;
        let mut worst = 0.0f64;
        for i in 0..=2000 {
            let t = i as f64 / 2000.0;
            let (u, v) = (1.0 - t, t);
            let x = 3.0 * u * u * v * 30.0 + 3.0 * u * v * v * 170.0 + v * v * v * 200.0;
            let y = 3.0 * u * u * v * 150.0 + 3.0 * u * v * v * -80.0 + v * v * v * 20.0;
            worst = worst.max(dist_point_segments((x, y), pts));
        }
        assert!(worst <= 0.75 * tol + 1e-4, "cubic deviation {worst}");
    }

    #[test]
    fn depth_and_budget_exhaustion_are_flagged() {
        let mut path = Path::new();
        path.move_to(Point::new(0.0, 0.0));
        path.quad_to(
            Point::new(500_000.0, 500_000.0),
            Point::new(1_000_000.0, 0.0),
        );
        let depth = flatten_detailed(&path, Transform2D::IDENTITY, 1.0, MAX_TOTAL_SEGMENTS);
        assert!(depth.depth_limited, "depth cap flagged, no certified bound");
        assert!(!depth.budget_limited);
        assert!(depth.contours[0].points.len() <= (1 << MAX_DEPTH) + 1);

        let budget = flatten_detailed(&path, Transform2D::IDENTITY, 1.0, 8);
        assert!(budget.budget_limited, "segment budget flagged");
        assert!(
            budget.segment_count <= 9,
            "segments: {}",
            budget.segment_count
        );
        // KMF.8 §13: even when truncated, the curve endpoint
        // survives (complete coarse contour, never open).
        assert_eq!(
            budget.contours[0].points.last().unwrap(),
            &(1_000_000.0, 0.0)
        );

        // KMF.10A §11: endpoint reserves cannot bypass the
        // aggregate ceiling (budget + one per curve verb).
        let mut many = Path::new();
        many.move_to(Point::new(0.0, 0.0));
        for i in 0..100 {
            many.quad_to(
                Point::new((i + 1) as f32 * 10.0, 50.0),
                Point::new((i + 1) as f32 * 20.0, 0.0),
            );
        }
        let limited = flatten_detailed(&many, Transform2D::IDENTITY, 1.0, 8);
        assert!(limited.budget_limited);
        assert!(
            limited.segment_count <= 8 + 100,
            "segments within budget+reserves: {}",
            limited.segment_count
        );
        assert_eq!(
            limited.contours[0].points.last().unwrap(),
            &(2000.0, 0.0),
            "final endpoint preserved"
        );
    }

    #[test]
    fn extreme_finite_coordinates_stay_finite() {
        let mut path = Path::new();
        path.move_to(Point::new(0.0, 0.0));
        path.cubic_to(
            Point::new(1e20, 1e20),
            Point::new(-1e20, 1e20),
            Point::new(1e20, 0.0),
        );
        let flat = flatten_detailed(&path, Transform2D::IDENTITY, 1.0, MAX_TOTAL_SEGMENTS);
        assert!(!flat.contours.is_empty());
        for c in &flat.contours {
            assert!(c.points.iter().all(|p| finite(*p)));
        }
        assert_eq!(flat.contours[0].points[0], (0.0, 0.0));
    }

    #[test]
    fn transform_and_density_scale_points() {
        let mut path = Path::new();
        path.move_to(Point::new(1.0, 2.0));
        path.line_to(Point::new(3.0, 4.0));
        let contours = flatten(&path, Transform2D::from_translation(10.0, 0.0), 2.0);
        assert_eq!(contours[0].points, vec![(22.0, 4.0), (26.0, 8.0)]);
    }
}
