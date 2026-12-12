//! Opacity masks at layer composite time.
//!
//! A mask entry is resolved once, when pushed: gradient masks
//! stay analytic (sampled per pixel in device logical space),
//! path masks are rasterized into a bounded alpha surface in
//! device physical pixels. Applying a mask multiplies each
//! finished layer pixel's premultiplied channels by the mask
//! factor exactly once — no repeated coverage multiplication
//! at shared edges, and the regular clip semantics of earlier
//! phases are untouched (masks compose with clips, they do
//! not replace them).

use crate::core::{Paint, Point};

use super::super::surface::RgbaSurface;

#[derive(Clone)]
pub(crate) enum MaskEntry {
    /// Analytic gradient alpha (device logical space).
    Gradient(Paint),
    /// Rasterized path coverage (device physical space).
    Raster {
        origin_x: i64,
        origin_y: i64,
        width: usize,
        height: usize,
        alphas: Vec<u8>,
    },
}

impl MaskEntry {
    /// Resolves a gradient mask entry (path masks are built by
    /// the backend, which owns density/clip rasterization).
    #[allow(dead_code)] // exercised by mask unit tests
    pub(crate) fn from_gradient(paint: Paint) -> Self {
        Self::Gradient(paint)
    }

    /// Mask factor at a device pixel given in both physical
    /// (raster masks) and logical (gradient masks) coordinates.
    pub(crate) fn factor_at(&self, device_physical: (i64, i64), device_logical: Point) -> u8 {
        match self {
            MaskEntry::Gradient(paint) => paint.sample_alpha(device_logical),
            MaskEntry::Raster {
                origin_x,
                origin_y,
                width,
                height,
                alphas,
            } => {
                let x = device_physical.0 - *origin_x;
                let y = device_physical.1 - *origin_y;
                if x < 0 || y < 0 || x as usize >= *width || y as usize >= *height {
                    0
                } else {
                    alphas[y as usize * width + x as usize]
                }
            }
        }
    }

    /// Multiplies the surface (whose pixel (0,0) sits at device
    /// physical `origin`) by this mask, once per pixel.
    /// Returns the number of pixels processed.
    pub(crate) fn apply_to(
        &self,
        surface: &mut RgbaSurface,
        origin_x: i64,
        origin_y: i64,
        density: f32,
    ) -> u64 {
        let (width, height) = surface.pixel_dimensions();
        let mut processed = 0u64;
        for y in 0..height {
            for x in 0..width {
                let device = (origin_x + x as i64, origin_y + y as i64);
                let logical = Point::new(
                    (device.0 as f32 + 0.5) / density,
                    (device.1 as f32 + 0.5) / density,
                );
                let factor = self.factor_at(device, logical);
                if factor == 0 {
                    surface.set_premult(x, y, crate::core::Premultiplied::TRANSPARENT);
                } else if factor < 255 {
                    let scaled = surface.premult_at(x, y).scaled(factor);
                    surface.set_premult(x, y, scaled);
                }
                processed += 1;
            }
        }
        processed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Color, GradientStop, Premultiplied};

    #[test]
    fn gradient_mask_fades_across_the_layer() {
        let mask = MaskEntry::from_gradient(Paint {
            brush: crate::core::Brush::linear_multi(
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                vec![
                    GradientStop::new(0.0, Color(255, 255, 255)),
                    GradientStop::with_alpha(1.0, Color(255, 255, 255), 0),
                ],
            ),
            ..Paint::default()
        });
        let factor_left = mask.factor_at((0, 0), Point::new(0.0, 5.0));
        let factor_right = mask.factor_at((9, 0), Point::new(9.5, 5.0));
        assert_eq!(factor_left, 255);
        assert!(
            factor_right < 40,
            "right edge should fade out: {factor_right}"
        );
    }

    #[test]
    fn raster_mask_zeroes_outside_and_scales_inside() {
        let mask = MaskEntry::Raster {
            origin_x: 2,
            origin_y: 2,
            width: 2,
            height: 1,
            alphas: vec![255, 128],
        };
        let mut surface = RgbaSurface::new_transparent_physical(6, 3).unwrap();
        for pixel in surface.pixels_mut() {
            *pixel = Premultiplied::from_rgb(Color(255, 255, 255));
        }
        let processed = mask.apply_to(&mut surface, 0, 0, 1.0);
        assert_eq!(processed, 18);
        assert_eq!(surface.premult_at(2, 2).a, 255);
        assert_eq!(surface.premult_at(3, 2).a, 128);
        // Outside the raster bounds the mask is zero.
        assert_eq!(surface.premult_at(0, 0), Premultiplied::TRANSPARENT);
        assert_eq!(surface.premult_at(5, 2), Premultiplied::TRANSPARENT);
    }
}
