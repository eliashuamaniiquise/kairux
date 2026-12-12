//! Drop shadows from alpha silhouettes: extract the layer's
//! alpha, dilate it by `spread`, shift it by the offset, blur
//! it, tint it with the shadow color and composite it *behind*
//! the layer content (all in premultiplied space).
//!
//! The legacy elevation shadow (`Painter::shadow`, used by
//! widget `elevation`) is untouched: this module serves the
//! advanced `ImageFilter::DropShadow` and shadows drawn inside
//! layers, where a real coverage mask is available.

use crate::core::ColorA;

use super::super::surface::RgbaSurface;
use super::blur::blur_alpha;

/// Dilates coverage by a Chebyshev radius (separable max
/// filter). Radius is clamped so pathological spreads stay
/// bounded; the backend further clamps spread to the layer.
fn dilate(values: &mut [f32], width: usize, height: usize, radius: usize) {
    if radius == 0 || width == 0 || height == 0 {
        return;
    }
    let mut tmp = vec![0.0f32; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut best = 0.0f32;
            for dx in -(radius as i64)..=(radius as i64) {
                let sx = (x as i64 + dx).clamp(0, width.saturating_sub(1) as i64) as usize;
                best = best.max(values[y * width + sx]);
            }
            tmp[y * width + x] = best;
        }
    }
    for y in 0..height {
        for x in 0..width {
            let mut best = 0.0f32;
            for dy in -(radius as i64)..=(radius as i64) {
                let sy = (y as i64 + dy).clamp(0, height.saturating_sub(1) as i64) as usize;
                best = best.max(tmp[sy * width + x]);
            }
            values[y * width + x] = best;
        }
    }
}

/// Applies a drop shadow behind the surface's current content.
/// `offset`/`blur_sigma`/`spread` are physical pixels.
/// Returns the number of pixels processed (diagnostics).
pub(crate) fn apply_drop_shadow(
    surface: &mut RgbaSurface,
    color: ColorA,
    offset: (i64, i64),
    blur_sigma: f32,
    spread: f32,
) -> u64 {
    let (width, height) = surface.pixel_dimensions();
    if width == 0 || height == 0 {
        return 0;
    }
    let mut silhouette: Vec<f32> = surface
        .pixels()
        .iter()
        .map(|pixel| f32::from(pixel.a) / 255.0)
        .collect();
    let spread_radius = if spread.is_finite() && spread > 0.0 {
        (spread.ceil() as usize).min(64)
    } else {
        0
    };
    dilate(&mut silhouette, width, height, spread_radius);
    // Shift by the offset into a fresh buffer (edges fall off).
    let mut shifted = vec![0.0f32; width * height];
    for y in 0..height {
        for x in 0..width {
            let sx = x as i64 - offset.0;
            let sy = y as i64 - offset.1;
            if sx >= 0 && sy >= 0 && (sx as usize) < width && (sy as usize) < height {
                shifted[y * width + x] = silhouette[sy as usize * width + sx as usize];
            }
        }
    }
    blur_alpha(&mut shifted, width, height, blur_sigma);
    let tint = color.premultiplied();
    let pixels = surface.pixels_mut();
    for (index, pixel) in pixels.iter_mut().enumerate() {
        let factor = (shifted[index].clamp(0.0, 1.0) * 255.0).round() as u8;
        if factor == 0 {
            continue;
        }
        let shadow = tint.scaled(factor);
        *pixel = pixel.source_over(shadow);
    }
    (width * height) as u64
}

/// Composites a tinted, blurred coverage mask over the surface
/// (the elevation-shadow path inside layers). `coverage` is a
/// bounded f32 mask whose pixel (0, 0) sits at device-local
/// (origin_x, origin_y) of the target surface.
#[allow(clippy::too_many_arguments)] // one call site; grouping would hide the geometry
pub(crate) fn composite_coverage_shadow(
    surface: &mut RgbaSurface,
    coverage: &mut [f32],
    mask_width: usize,
    mask_height: usize,
    origin_x: i64,
    origin_y: i64,
    color: ColorA,
    blur_sigma: f32,
) -> u64 {
    if mask_width == 0 || mask_height == 0 {
        return 0;
    }
    blur_alpha(coverage, mask_width, mask_height, blur_sigma);
    let tint = color.premultiplied();
    let mut processed = 0u64;
    for row in 0..mask_height {
        for col in 0..mask_width {
            let factor = (coverage[row * mask_width + col].clamp(0.0, 1.0) * 255.0).round() as u8;
            if factor == 0 {
                continue;
            }
            let x = origin_x + col as i64;
            let y = origin_y + row as i64;
            if x < 0 || y < 0 {
                continue;
            }
            let shadow = tint.scaled(factor);
            let dst = surface.premult_at(x as usize, y as usize);
            surface.set_premult(x as usize, y as usize, dst.source_over(shadow));
            processed += 1;
        }
    }
    processed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Color, Premultiplied};

    #[test]
    fn drop_shadow_appears_behind_offset_content() {
        let mut surface = RgbaSurface::new_transparent_physical(20, 20).unwrap();
        // Opaque white block at (5..10, 5..10).
        for y in 5..10 {
            for x in 5..10 {
                surface.set_premult(x, y, Premultiplied::from_rgb(Color(255, 255, 255)));
            }
        }
        let processed =
            apply_drop_shadow(&mut surface, ColorA::new(0, 0, 0, 128), (3, 2), 1.0, 0.0);
        assert_eq!(processed, 400);
        // Content intact (white over its own shadow).
        assert_eq!(surface.premult_at(7, 7).a, 255);
        // Shadow visible where only the offset silhouette lands:
        // (12, 8) is right of the block, inside the shifted copy.
        let shadowed = surface.premult_at(12, 8);
        assert!(shadowed.a > 10, "shadow alpha = {}", shadowed.a);
        assert!(shadowed.r <= shadowed.a);
        // Far corner untouched.
        assert_eq!(surface.premult_at(0, 19), Premultiplied::TRANSPARENT);
    }

    #[test]
    fn transparent_content_casts_no_shadow() {
        let mut surface = RgbaSurface::new_transparent_physical(8, 8).unwrap();
        apply_drop_shadow(&mut surface, ColorA::new(0, 0, 0, 255), (2, 2), 2.0, 1.0);
        assert!(
            surface
                .pixels()
                .iter()
                .all(|p| *p == Premultiplied::TRANSPARENT),
            "empty silhouette must stay empty"
        );
    }
}
