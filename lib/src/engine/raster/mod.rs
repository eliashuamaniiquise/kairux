//! CPU vector rasterizer: flattens paths and fills/strokes
//! them with per-pixel coverage onto a `Surface`.
//!
//! Pipeline per DrawPath command: apply the command transform
//! (logical), scale by density to physical pixels, flatten
//! curves adaptively, then scanline-fill (or stroke-outline +
//! fill) clipped to the effective clip rect in physical
//! pixels — rows outside the clip are never processed. The
//! existing fast primitives (rects, images, shadows, text) do
//! not come through here; they keep their optimized paths.

pub(super) mod curves;
mod scanline;

use crate::core::{Paint, PaintStyle};
use crate::core::{Path, Transform2D};

use super::surface::{Clip, Surface};

/// Total (transform × density) mapping and its inverse, for
/// evaluating gradients in the path's local logical space.
fn total_mapping(transform: Transform2D, density: f32) -> (Transform2D, Option<Transform2D>) {
    let total = Transform2D::from_scale(density, density).concat(transform);
    (total, total.inverse())
}

/// Rasterizes one vector path with `paint` under `transform`,
/// clipped to `clip` (logical pixels, from the backend stack).
pub(super) fn draw_path(
    surface: &mut Surface,
    path: &Path,
    transform: Transform2D,
    paint: &Paint,
    clip: Clip,
) {
    if paint.opacity == 0 || !paint.is_finite() {
        return;
    }
    let density = surface.density();
    let (width, height) = surface.pixel_dimensions();
    let physical_clip = clip.scaled_f32(density).clamped(width, height);
    if physical_clip.right <= physical_clip.left || physical_clip.bottom <= physical_clip.top {
        return;
    }
    let (total, inverse_total) = total_mapping(transform, density);
    let contours = curves::flatten(path, total, 1.0);

    match paint.style {
        PaintStyle::Fill => {
            scanline::fill(surface, &contours, paint, physical_clip, inverse_total);
        }
        PaintStyle::Stroke => {
            let outlines = scanline::stroke_outlines(&contours, paint.stroke_width * density);
            if outlines.is_empty() {
                return;
            }
            // Same brush/opacity/rule, executed as fills.
            let fill_paint = Paint {
                style: PaintStyle::Fill,
                ..*paint
            };
            scanline::fill(
                surface,
                &outlines,
                &fill_paint,
                physical_clip,
                inverse_total,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;
    use crate::core::{Brush, FillRule};
    use crate::core::{Point, Rect};

    fn render(path: &Path, paint: &Paint) -> Vec<Color> {
        let mut surface = Surface::new(40, 30, Color(0, 0, 0)).unwrap();
        let clip = Clip {
            left: 0,
            top: 0,
            right: 40,
            bottom: 30,
        };
        draw_path(&mut surface, path, Transform2D::IDENTITY, paint, clip);
        surface.pixels().to_vec()
    }

    #[test]
    fn circle_fill_paints_inside_and_antialiases_edges() {
        let mut path = Path::new();
        path.add_circle(Point::new(20.0, 15.0), 10.0);
        let pixels = render(&path, &Paint::solid(Color(255, 255, 255)));
        let at = |x: usize, y: usize| pixels[y * 40 + x];
        assert_eq!(at(20, 15), Color(255, 255, 255)); // center: full coverage
        assert_eq!(at(0, 0), Color(0, 0, 0)); // far outside
        // On the rim there must be partial-coverage pixels
        // (geometric antialiasing, not a hard 1-bit edge).
        let rim_partial = (0..30)
            .flat_map(|y| (0..40).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let c = at(x, y);
                c != Color(0, 0, 0) && c != Color(255, 255, 255)
            })
            .count();
        assert!(rim_partial > 0, "se esperaba cobertura parcial en el borde");
    }

    #[test]
    fn even_odd_punches_overlapping_contours() {
        // Two overlapping squares: the overlap region is filled
        // under NonZero (winding 2) but empty under EvenOdd.
        let build = |rule: FillRule| {
            let mut path = Path::new();
            path.add_rect(Rect::new(5.0, 5.0, 20.0, 20.0));
            path.add_rect(Rect::new(15.0, 5.0, 20.0, 20.0));
            let paint = Paint::solid(Color(255, 255, 255)).with_fill_rule(rule);
            render(&path, &paint)
        };
        let nonzero = build(FillRule::NonZero);
        let evenodd = build(FillRule::EvenOdd);
        // Overlap center (20, 15): inside both squares.
        assert_eq!(nonzero[15 * 40 + 20], Color(255, 255, 255));
        assert_eq!(evenodd[15 * 40 + 20], Color(0, 0, 0));
        // Non-overlapped parts stay filled under both rules.
        assert_eq!(evenodd[15 * 40 + 8], Color(255, 255, 255));
    }

    #[test]
    fn stroke_draws_centerline_and_corners() {
        let mut path = Path::new();
        path.move_to(Point::new(5.0, 15.0));
        path.line_to(Point::new(35.0, 15.0));
        let pixels = render(&path, &Paint::stroke(Color(255, 255, 255), 3.0));
        let at = |x: usize, y: usize| pixels[y * 40 + x];
        assert_eq!(at(20, 15), Color(255, 255, 255));
        assert_eq!(at(20, 10), Color(0, 0, 0));
    }

    #[test]
    fn circle_stroke_is_continuous_all_around() {
        // Regression: join octagons with opposite winding to the
        // segment quads cancel under NonZero in overlaps and
        // punch dotted gaps along curves.
        let mut path = Path::new();
        path.add_circle(Point::new(20.0, 15.0), 10.0);
        let pixels = render(&path, &Paint::stroke(Color(255, 255, 255), 3.0));
        for step in 0..72 {
            let angle = (step as f32) * core::f32::consts::TAU / 72.0;
            let x = (20.0 + 10.0 * angle.cos()).round() as usize;
            let y = (15.0 + 10.0 * angle.sin()).round() as usize;
            assert_ne!(
                pixels[y * 40 + x],
                Color(0, 0, 0),
                "gap in the circular stroke at step {step}"
            );
        }
    }

    #[test]
    fn gradient_fill_varies_along_axis() {
        let mut path = Path::new();
        path.add_rect(Rect::new(0.0, 0.0, 40.0, 30.0));
        let paint = Paint {
            brush: Brush::LinearGradient {
                from: Point::new(0.0, 0.0),
                to: Point::new(40.0, 0.0),
                top: Color(0, 0, 0),
                bottom: Color(255, 255, 255),
            },
            ..Paint::default()
        };
        let pixels = render(&path, &paint);
        let left = pixels[15 * 40 + 2].0;
        let right = pixels[15 * 40 + 37].0;
        assert!(right > left + 100, "left={left} right={right}");
    }
}
