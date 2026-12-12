//! Adaptive flattening of vector paths into polylines.
//!
//! Curves are subdivided by recursive de Casteljau splitting
//! until they are flat within `FLATNESS_TOLERANCE` physical
//! pixels, with a hard depth cap (`MAX_DEPTH`) so degenerate
//! or extreme inputs can never generate unbounded segment
//! counts. Non-finite points simply break the affected
//! segment (the contour keeps what remains usable).

use crate::core::{Path, PathVerb, Point, Transform2D};

/// Flatness tolerance in physical pixels.
pub(super) const FLATNESS_TOLERANCE: f32 = 0.25;
/// Hard subdivision depth cap: at most 2^10 segments per curve.
pub(super) const MAX_DEPTH: u32 = 10;

/// One flattened contour in physical pixels.
#[derive(Clone, Debug, Default)]
pub(super) struct FlatContour {
    pub(super) points: Vec<(f32, f32)>,
    pub(super) closed: bool,
}

fn to_physical(point: Point, transform: Transform2D, density: f32) -> (f32, f32) {
    let p = transform.map_point(point);
    (p.x * density, p.y * density)
}

fn finite(p: (f32, f32)) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

fn midpoint(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
}

/// Distance from `p` to segment `a..b` (2D, physical pixels).
fn distance_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let len2 = ab.0 * ab.0 + ab.1 * ab.1;
    if len2 <= 0.0 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * ab.0 + (p.1 - a.1) * ab.1) / len2).clamp(0.0, 1.0);
    let proj = (a.0 + ab.0 * t, a.1 + ab.1 * t);
    ((p.0 - proj.0).powi(2) + (p.1 - proj.1).powi(2)).sqrt()
}

fn flatten_quad(
    out: &mut Vec<(f32, f32)>,
    p0: (f32, f32),
    c: (f32, f32),
    p1: (f32, f32),
    depth: u32,
) {
    if depth >= MAX_DEPTH || distance_to_segment(c, p0, p1) <= FLATNESS_TOLERANCE {
        out.push(p1);
        return;
    }
    let m01 = midpoint(p0, c);
    let m12 = midpoint(c, p1);
    let mid = midpoint(m01, m12);
    flatten_quad(out, p0, m01, mid, depth + 1);
    flatten_quad(out, mid, m12, p1, depth + 1);
}

fn flatten_cubic(
    out: &mut Vec<(f32, f32)>,
    p0: (f32, f32),
    c1: (f32, f32),
    c2: (f32, f32),
    p1: (f32, f32),
    depth: u32,
) {
    let flat = distance_to_segment(c1, p0, p1) <= FLATNESS_TOLERANCE
        && distance_to_segment(c2, p0, p1) <= FLATNESS_TOLERANCE;
    if depth >= MAX_DEPTH || flat {
        out.push(p1);
        return;
    }
    let m01 = midpoint(p0, c1);
    let m12 = midpoint(c1, c2);
    let m23 = midpoint(c2, p1);
    let m012 = midpoint(m01, m12);
    let m123 = midpoint(m12, m23);
    let mid = midpoint(m012, m123);
    flatten_cubic(out, p0, m01, m012, mid, depth + 1);
    flatten_cubic(out, mid, m123, m23, p1, depth + 1);
}

/// Flattens `path` under `transform` at `density` into physical
/// polylines. Fill closes open contours implicitly (standard
/// scanline semantics); `closed` only matters for stroking.
pub(super) fn flatten(path: &Path, transform: Transform2D, density: f32) -> Vec<FlatContour> {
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
                    flatten_quad(&mut contour.points, from, c, point, 0);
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
                    flatten_cubic(&mut contour.points, from, c1, c2, point, 0);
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
    contours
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

    #[test]
    fn transform_and_density_scale_points() {
        let mut path = Path::new();
        path.move_to(Point::new(1.0, 2.0));
        path.line_to(Point::new(3.0, 4.0));
        let contours = flatten(&path, Transform2D::from_translation(10.0, 0.0), 2.0);
        assert_eq!(contours[0].points, vec![(22.0, 4.0), (26.0, 8.0)]);
    }
}
