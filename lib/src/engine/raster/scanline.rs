//! Scanline coverage rasterization into a union mask.
//!
//! Technique (no global supersampling): edges are bucketed by
//! the pixel rows they span (edge table); each pixel row is
//! sampled at `SUB_ROWS` sub-rows and edge crossings there
//! produce active spans (decided by the fill rule). Spans are
//! **merged per sub-row** before accumulating coverage, so
//! overlapping shapes (stroke outlines at joins, self-
//! intersecting paths) contribute their union area once —
//! compositing then blends each pixel exactly once, which is
//! what makes translucent strokes correct at joins (no double
//! blending). Coverage is exact horizontally and 4×-sampled
//! vertically. The mask is bounded to the shapes' extent
//! intersected with the clip, and rows without edges are
//! never visited.
//!
//! Gradient evaluation happens in the path's local logical
//! space: the caller passes the inverse of the total
//! (transform × density) mapping so each pixel center can be
//! mapped back before sampling the paint.

use crate::core::Paint;
use crate::core::{BlendMode, ColorA, FillRule, Premultiplied};
use crate::core::{Point, Rect, Transform2D};

use super::super::surface::{Clip, RgbaSurface, Surface};
use super::curves::FlatContour;

/// Vertical sub-rows per pixel row for coverage accumulation.
const SUB_ROWS: usize = 4;

struct Crossing {
    x: f32,
    winding: i32,
}

/// One contour segment prepared for the edge table.
struct EdgeWork {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    winding: i32,
}

/// Geometric coverage in physical pixels over a bounded rect.
#[derive(Clone, Debug)]
pub(super) struct CoverageMask {
    pub(super) x: usize,
    pub(super) y: usize,
    pub(super) width: usize,
    pub(super) height: usize,
    /// Coverage fractions 0.0..=1.0, row-major.
    pub(super) values: Vec<f32>,
}

/// Rasterizes contours into a union coverage mask (no blending
/// with the destination happens here).
pub(super) fn rasterize_union(
    contours: &[FlatContour],
    clip: Clip,
    rule: FillRule,
) -> CoverageMask {
    // Mask bounds: finite contour extent intersected with clip.
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    for contour in contours {
        for &(x, y) in &contour.points {
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            bounds = Some(match bounds {
                None => (x, y, x, y),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            });
        }
    }
    let empty = CoverageMask {
        x: clip.left,
        y: clip.top,
        width: 0,
        height: 0,
        values: Vec::new(),
    };
    let Some((bx0, by0, bx1, by1)) = bounds else {
        return empty;
    };
    let mask_x = (bx0.floor() as i64).max(clip.left as i64).max(0) as usize;
    let mask_y = (by0.floor() as i64).max(clip.top as i64).max(0) as usize;
    let mask_right = (bx1.ceil() as i64).min(clip.right as i64);
    let mask_bottom = (by1.ceil() as i64).min(clip.bottom as i64);
    if mask_right <= mask_x as i64 || mask_bottom <= mask_y as i64 {
        return empty;
    }
    let width = (mask_right - mask_x as i64) as usize;
    let height = (mask_bottom - mask_y as i64) as usize;

    // Edge table: segments bucketed by the pixel rows they span.
    let mut edges: Vec<EdgeWork> = Vec::new();
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); height];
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
                continue;
            }
            let first_row = (lo.floor() as i64).max(mask_y as i64);
            let last_row = ((hi.ceil() as i64) - 1).min(mask_y as i64 + height as i64 - 1);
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
                buckets[(row as usize) - mask_y].push(index);
            }
        }
    }
    if edges.is_empty() {
        return empty;
    }

    let mut values = vec![0.0f32; width * height];
    let mut crossings: Vec<Crossing> = Vec::new();
    let mut intervals: Vec<(f32, f32)> = Vec::new();

    for (row_offset, candidates) in buckets.iter().enumerate() {
        if candidates.is_empty() {
            continue;
        }
        let row = mask_y + row_offset;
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
            active_intervals(&crossings, rule, &mut intervals);
            accumulate_union(
                &intervals,
                mask_x,
                &mut values[row_offset * width..(row_offset + 1) * width],
            );
        }
    }

    CoverageMask {
        x: mask_x,
        y: mask_y,
        width,
        height,
        values,
    }
}

/// Active spans (left, right) of one sub-row under the fill
/// rule, in crossing order.
fn active_intervals(crossings: &[Crossing], rule: FillRule, out: &mut Vec<(f32, f32)>) {
    out.clear();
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
        if active && right.x > left.x {
            out.push((left.x, right.x));
        }
    }
}

/// Adds merged (union) horizontal coverage of one sub-row into
/// a mask row: overlapping spans count their area once.
fn accumulate_union(intervals: &[(f32, f32)], mask_x: usize, row_values: &mut [f32]) {
    let mut merged: Option<(f32, f32)> = None;
    let flush = |span: (f32, f32), row_values: &mut [f32]| {
        let first = ((span.0.floor() as i64) - mask_x as i64).clamp(0, row_values.len() as i64);
        let last = ((span.1.ceil() as i64) - mask_x as i64).clamp(0, row_values.len() as i64);
        for idx in first..last {
            let px = (mask_x as i64 + idx) as f32;
            let overlap = (span.1.min(px + 1.0) - span.0.max(px)).clamp(0.0, 1.0);
            row_values[idx as usize] += overlap / SUB_ROWS as f32;
        }
    };
    for &span in intervals {
        match merged {
            None => merged = Some(span),
            Some((start, end)) if span.0 <= end => {
                merged = Some((start, end.max(span.1)));
            }
            Some(done) => {
                flush(done, row_values);
                merged = Some(span);
            }
        }
    }
    if let Some(done) = merged {
        flush(done, row_values);
    }
}

/// Composites a coverage mask with `paint` onto the surface in
/// one blend per pixel: coverage × paint opacity × sampled
/// paint alpha, each factor applied exactly once. Rotated
/// clip regions (local rect + inverse transform) reject
/// pixels whose centers fall outside them.
pub(super) fn composite_mask(
    surface: &mut Surface,
    mask: &CoverageMask,
    paint: &Paint,
    inverse_total: Option<Transform2D>,
    rotated_clips: &[(Rect, Transform2D)],
) {
    if paint.opacity == 0 || mask.width == 0 || mask.height == 0 {
        return;
    }
    let density = surface.density();
    for row_offset in 0..mask.height {
        let row = mask.y + row_offset;
        for col_offset in 0..mask.width {
            let coverage = mask.values[row_offset * mask.width + col_offset];
            if coverage <= 0.0 {
                continue;
            }
            let column = mask.x + col_offset;
            let device = Point::new(
                (column as f32 + 0.5) / density,
                (row as f32 + 0.5) / density,
            );
            if !rotated_clips.is_empty() {
                let inside = rotated_clips
                    .iter()
                    .all(|(rect, inverse)| rect.contains(inverse.map_point(device)));
                if !inside {
                    continue;
                }
            }
            let local = inverse_total
                .map(|inv| inv.map_point(Point::new(column as f32 + 0.5, row as f32 + 0.5)))
                .unwrap_or_else(|| paint.gradient_origin());
            let (color, sample_alpha) = paint.sample(local);
            let coverage_byte = (coverage * f32::from(paint.opacity) * f32::from(sample_alpha)
                / 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            if coverage_byte == 0 {
                continue;
            }
            if paint.blend_mode != BlendMode::SourceOver {
                // Non-default modes blend premultiplied against
                // the opaque destination and flatten by
                // unpremultiplying (the main surface has no
                // alpha to keep; separable modes stay opaque).
                let source = Premultiplied::from_color_a(ColorA {
                    r: color.0,
                    g: color.1,
                    b: color.2,
                    a: coverage_byte,
                });
                let dst = *surface.pixel_mut(column, row);
                let background = surface.background();
                let blended = source.blend(paint.blend_mode, Premultiplied::from_rgb(dst));
                // Alpha-reducing modes (Source/SourceIn/…) erase
                // toward transparent; the opaque framebuffer
                // presents that over its background color.
                *surface.pixel_mut(column, row) = if blended.a == 255 {
                    blended.to_color_a().rgb()
                } else {
                    blended
                        .source_over(Premultiplied::from_rgb(background))
                        .to_color_a()
                        .rgb()
                };
            } else if coverage_byte == 255 {
                *surface.pixel_mut(column, row) = color;
            } else {
                surface.blend(column, row, color, coverage_byte);
            }
        }
    }
}

/// Composites a coverage mask onto an RGBA layer surface:
/// same single-blend-per-pixel rule as the RGB path, but the
/// destination keeps real premultiplied alpha and the paint's
/// blend mode applies in full. Mask pixel (0, 0) sits at
/// device-physical (`origin_x`, `origin_y`); gradient sampling
/// and rotated-clip tests still run in device space, so a
/// layer pixel at local (x, y) samples at physical
/// (origin + x, origin + y).
#[allow(clippy::too_many_arguments)]
pub(super) fn composite_mask_rgba(
    surface: &mut RgbaSurface,
    mask: &CoverageMask,
    paint: &Paint,
    inverse_total: Option<Transform2D>,
    rotated_clips: &[(Rect, Transform2D)],
    origin_x: i64,
    origin_y: i64,
    density: f32,
) {
    if paint.opacity == 0 || mask.width == 0 || mask.height == 0 {
        return;
    }
    for row_offset in 0..mask.height {
        for col_offset in 0..mask.width {
            let coverage = mask.values[row_offset * mask.width + col_offset];
            if coverage <= 0.0 {
                continue;
            }
            // Mask origin -> layer-local -> device physical.
            let local_x = mask.x as i64 + col_offset as i64;
            let local_y = mask.y as i64 + row_offset as i64;
            let device_x = origin_x + local_x;
            let device_y = origin_y + local_y;
            if !rotated_clips.is_empty() {
                let device = Point::new(
                    (device_x as f32 + 0.5) / density,
                    (device_y as f32 + 0.5) / density,
                );
                let inside = rotated_clips
                    .iter()
                    .all(|(rect, inverse)| rect.contains(inverse.map_point(device)));
                if !inside {
                    continue;
                }
            }
            let local = inverse_total
                .map(|inv| inv.map_point(Point::new(device_x as f32 + 0.5, device_y as f32 + 0.5)))
                .unwrap_or_else(|| paint.gradient_origin());
            let (color, sample_alpha) = paint.sample(local);
            let coverage_byte = (coverage * f32::from(paint.opacity) * f32::from(sample_alpha)
                / 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            if coverage_byte == 0 {
                continue;
            }
            let source = Premultiplied::from_color_a(ColorA {
                r: color.0,
                g: color.1,
                b: color.2,
                a: coverage_byte,
            });
            if local_x >= 0 && local_y >= 0 {
                surface.blend_pixel(local_x as usize, local_y as usize, source, paint.blend_mode);
            }
        }
    }
}
