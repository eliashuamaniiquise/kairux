//! Scanline fill with per-pixel coverage.
//!
//! Technique (no global supersampling): each pixel row is
//! sampled at `SUB_ROWS` sub-rows; at every sub-row, contour
//! edges crossing the scanline contribute signed intersections
//! (sorted by x). Between consecutive crossings the active
//! interval is decided by the fill rule (non-zero winding or
//! even-odd parity), and edge pixels accumulate analytic
//! horizontal coverage from the fractional intersection
//! positions. Coverage is therefore exact horizontally and
//! 4×-sampled vertically — a coverage mask, cheap and sharp
//! for lines and curves alike. Rows outside the physical clip
//! are never processed.
//!
//! Gradient evaluation happens in the path's local logical
//! space: the caller passes the inverse of the total
//! (transform × density) mapping so each pixel center can be
//! mapped back before calling `Paint::gradient_t`.

use crate::core::Transform2D;
use crate::core::{FillRule, Paint};

use super::super::surface::{Clip, Surface};
use super::curves::FlatContour;

/// Vertical sub-rows per pixel row for coverage accumulation.
const SUB_ROWS: usize = 4;

struct Crossing {
    x: f32,
    winding: i32,
}

/// One contour segment prepared for the edge table: endpoints,
/// vertical span and winding sign (filled contours always
/// close implicitly, so the last→first segment participates).
struct EdgeWork {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    winding: i32,
}

/// Fills `contours` (physical pixels) with `paint`, clipped to
/// `clip` (physical). `inverse_total` maps a physical point
/// back to the path's local logical space for gradients.
///
/// Edges are bucketed by the pixel rows they span (edge table),
/// so each sub-row only tests segments crossing that row —
/// cost is proportional to edge/row incidences, not
/// rows × segments.
pub(super) fn fill(
    surface: &mut Surface,
    contours: &[FlatContour],
    paint: &Paint,
    clip: Clip,
    inverse_total: Option<Transform2D>,
) {
    if paint.opacity == 0 || contours.is_empty() {
        return;
    }
    let clip_width = clip.right.saturating_sub(clip.left);
    if clip_width == 0 || clip.bottom <= clip.top {
        return;
    }
    // Build the edge list and bucket indices by first covered row.
    let mut edges: Vec<EdgeWork> = Vec::new();
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); clip.bottom - clip.top];
    for contour in contours {
        let points = &contour.points;
        if points.len() < 2 {
            continue;
        }
        for i in 0..points.len() {
            let (x1, y1) = points[i % points.len()];
            let (x2, y2) = points[(i + 1) % points.len()];
            if !x1.is_finite() || !y1.is_finite() || !x2.is_finite() || !y2.is_finite() {
                continue;
            }
            let (lo, hi) = if y1 <= y2 { (y1, y2) } else { (y2, y1) };
            if hi <= lo {
                continue; // horizontal segment: no fill area
            }
            // Pixel rows whose sub-row samples can hit [lo, hi).
            let first_row = (lo.floor() as i64).max(clip.top as i64);
            let last_row = ((hi.ceil() as i64) - 1).min(clip.bottom as i64 - 1);
            if first_row > last_row {
                continue;
            }
            let index = edges.len() as u32;
            edges.push(EdgeWork {
                x1,
                y1,
                x2,
                y2,
                winding: if y2 > y1 { 1 } else { -1 },
            });
            for row in first_row..=last_row {
                buckets[(row as usize) - clip.top].push(index);
            }
        }
    }
    if edges.is_empty() {
        return;
    }

    // One reusable coverage row (physical pixels across the clip).
    let mut coverage = vec![0.0f32; clip_width];
    let mut crossings: Vec<Crossing> = Vec::new();

    // Only rows present in the edge table are visited: a small
    // shape must not pay a full-surface row loop per command.
    for (row_offset, candidates) in buckets.iter().enumerate() {
        if candidates.is_empty() {
            continue;
        }
        let row = clip.top + row_offset;
        coverage.fill(0.0);
        {
            for sub in 0..SUB_ROWS {
                let y = row as f32 + (sub as f32 + 0.5) / SUB_ROWS as f32;
                crossings.clear();
                for &edge_idx in candidates {
                    let edge = &edges[edge_idx as usize];
                    let (lo, hi) = if edge.y1 <= edge.y2 {
                        (edge.y1, edge.y2)
                    } else {
                        (edge.y2, edge.y1)
                    };
                    if y < lo || y >= hi {
                        continue;
                    }
                    let t = (y - edge.y1) / (edge.y2 - edge.y1);
                    crossings.push(Crossing {
                        x: edge.x1 + (edge.x2 - edge.x1) * t,
                        winding: edge.winding,
                    });
                }
                if crossings.is_empty() {
                    continue;
                }
                crossings.sort_by(|a, b| a.x.total_cmp(&b.x));
                accumulate_spans(&crossings, paint.fill_rule, row, clip.left, &mut coverage);
            }
        }
        paint_row(surface, row, clip.left, &coverage, paint, inverse_total);
    }
}

/// Adds horizontal coverage for the active spans of one sub-row.
fn accumulate_spans(
    crossings: &[Crossing],
    rule: FillRule,
    _row: usize,
    clip_left: usize,
    coverage: &mut [f32],
) {
    let mut winding: i32 = 0;
    let mut parity = false;
    for pair in crossings.windows(2) {
        let (left, right) = (&pair[0], &pair[1]);
        winding += left.winding;
        parity = !parity;
        let active = match rule {
            FillRule::NonZero => winding != 0,
            FillRule::EvenOdd => parity,
        };
        if !active || right.x <= left.x {
            continue;
        }
        // Pixel columns overlapped by [left.x, right.x).
        let first = ((left.x.floor() as i64) - clip_left as i64).clamp(0, coverage.len() as i64);
        let last = ((right.x.ceil() as i64) - clip_left as i64).clamp(0, coverage.len() as i64);
        for idx in first..last {
            let px = (clip_left as i64 + idx) as f32;
            let overlap = (right.x.min(px + 1.0) - left.x.max(px)).clamp(0.0, 1.0);
            coverage[idx as usize] += overlap / SUB_ROWS as f32;
        }
    }
}

/// Blends one finished row: coverage × paint opacity, with the
/// gradient evaluated at each pixel center (local space).
fn paint_row(
    surface: &mut Surface,
    row: usize,
    clip_left: usize,
    coverage: &[f32],
    paint: &Paint,
    inverse_total: Option<Transform2D>,
) {
    let opacity = f32::from(paint.opacity) / 255.0;
    for (idx, &cov) in coverage.iter().enumerate() {
        if cov <= 0.0 {
            continue;
        }
        let column = clip_left + idx;
        let coverage_byte = (cov.clamp(0.0, 1.0) * opacity * 255.0).round() as u8;
        if coverage_byte == 0 {
            continue;
        }
        let color = match paint.brush {
            crate::core::Brush::Solid(color) => color,
            crate::core::Brush::LinearGradient { .. } => {
                let t = inverse_total
                    .map(|inv| {
                        let local = inv.map_point(crate::core::Point::new(
                            column as f32 + 0.5,
                            row as f32 + 0.5,
                        ));
                        paint.gradient_t(local)
                    })
                    .unwrap_or(0.0);
                paint.color_at(t)
            }
        };
        if coverage_byte == 255 {
            *surface.pixel_mut(column, row) = color;
        } else {
            surface.blend(column, row, color, coverage_byte);
        }
    }
}

/// Builds stroke outlines (filled polygons) for a flattened
/// contour set: one quad per segment plus octagons at joins
/// and open ends (round joins/caps). Overlapping outlines of
/// translucent strokes double-blend at seams — a documented
/// Phase-02 limitation (opaque strokes, the common case, are
/// exact). `width` is in physical pixels.
pub(super) fn stroke_outlines(contours: &[FlatContour], width: f32) -> Vec<FlatContour> {
    if !(width.is_finite() && width > 0.0) {
        return Vec::new();
    }
    let half = width / 2.0;
    let mut outlines = Vec::new();

    let quad = |a: (f32, f32), b: (f32, f32)| -> Option<FlatContour> {
        let dir = (b.0 - a.0, b.1 - a.1);
        let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt();
        if !(len.is_finite() && len > 0.0) {
            return None;
        }
        let n = (-dir.1 / len * half, dir.0 / len * half);
        Some(FlatContour {
            points: vec![
                (a.0 + n.0, a.1 + n.1),
                (b.0 + n.0, b.1 + n.1),
                (b.0 - n.0, b.1 - n.1),
                (a.0 - n.0, a.1 - n.1),
            ],
            closed: true,
        })
    };

    let octagon = |center: (f32, f32)| -> FlatContour {
        // Points in decreasing angle order: same winding sign as
        // the segment quads (left-normal first). Opposite signs
        // would cancel under the NonZero rule in overlaps and
        // punch dotted gaps along curves (caught visually).
        let mut points = Vec::with_capacity(8);
        for i in 0..8 {
            let angle = -(i as f32) * core::f32::consts::FRAC_PI_4;
            points.push((center.0 + half * angle.cos(), center.1 + half * angle.sin()));
        }
        FlatContour {
            points,
            closed: true,
        }
    };

    for contour in contours {
        let points = &contour.points;
        if points.len() < 2 {
            continue;
        }
        let segments = if contour.closed {
            points.len()
        } else {
            points.len() - 1
        };
        for i in 0..segments {
            let a = points[i % points.len()];
            let b = points[(i + 1) % points.len()];
            if let Some(outline) = quad(a, b) {
                outlines.push(outline);
            }
        }
        // Round joins at interior vertices (+ closing vertex).
        let join_count = if contour.closed {
            points.len()
        } else {
            points.len().saturating_sub(2)
        };
        for i in 0..join_count {
            let vertex = if contour.closed {
                points[i % points.len()]
            } else {
                points[i + 1]
            };
            if vertex.0.is_finite() && vertex.1.is_finite() {
                outlines.push(octagon(vertex));
            }
        }
        if !contour.closed {
            for end in [points[0], *points.last().unwrap()] {
                if end.0.is_finite() && end.1.is_finite() {
                    outlines.push(octagon(end));
                }
            }
        }
    }
    outlines
}
