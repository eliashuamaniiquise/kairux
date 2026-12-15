//! Drop shadows from alpha silhouettes: extract the layer's
//! alpha, dilate it by `spread`, shift it by the offset, blur
//! it, tint it with the shadow color and composite it *behind*
//! the layer content (all in premultiplied space).
//!
//! The legacy elevation shadow (`Painter::shadow`, used by
//! widget `elevation`) is untouched: this module serves the
//! advanced `ImageFilter::DropShadow` and shadows drawn inside
//! layers, where a real coverage mask is available.
//!
//! KPA-06A: dilation is a separable sliding-window maximum
//! (O(n) instead of O(n·radius), exact same clamped-window
//! maxima), and all full-surface temporaries live in a
//! caller-owned `ShadowScratch` reused across calls.

use crate::core::ColorA;

use super::super::surface::RgbaSurface;
use super::blur::{blur_alpha_scratch, ensure_len_f32, trim_scratch_vec};

/// Reusable full-surface f32 temporaries for shadow work
/// (owned by the CPU backend; contents overwritten per call).
#[derive(Default)]
pub(crate) struct ShadowScratch {
    silhouette: Vec<f32>,
    shifted: Vec<f32>,
    tmp: Vec<f32>,
}

impl ShadowScratch {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Blur scratch shared with `composite_coverage_shadow_scratch`.
    pub(crate) fn blur_tmp(&mut self) -> &mut Vec<f32> {
        &mut self.tmp
    }

    /// Lifecycle trim (KPA-09A): same policy as `BlurScratch`.
    pub(crate) fn trim(&mut self) {
        let total: usize =
            (self.silhouette.capacity() + self.shifted.capacity() + self.tmp.capacity())
                * size_of::<f32>();
        if total <= 16 * 1024 * 1024 {
            return;
        }
        trim_scratch_vec(&mut self.silhouette);
        trim_scratch_vec(&mut self.shifted);
        trim_scratch_vec(&mut self.tmp);
    }
}

/// Sliding-window maximum over `get(0..len)` with clamped
/// windows `[x-radius, x+radius]` intersected with `[0, len)`
/// (clamping only replicates edge values already inside the
/// intersected window, so maxima are identical). `deque` is a
/// reusable monotonic-queue buffer.
fn sliding_max<F: Fn(usize) -> f32, G: FnMut(usize, f32)>(
    len: usize,
    radius: usize,
    get: F,
    mut set: G,
    deque: &mut Vec<usize>,
) {
    deque.clear();
    let mut head = 0usize;
    let mut hi_added: i64 = -1;
    for x in 0..len {
        let lo = x.saturating_sub(radius);
        let hi = (x + radius).min(len - 1);
        while hi_added < hi as i64 {
            hi_added += 1;
            let idx = hi_added as usize;
            let value = get(idx);
            while deque.len() > head && get(deque[deque.len() - 1]) <= value {
                deque.pop();
            }
            deque.push(idx);
        }
        while head < deque.len() && deque[head] < lo {
            head += 1;
        }
        set(x, get(deque[head]));
    }
}

/// Dilates coverage by a Chebyshev radius (separable max
/// filter). Radius is clamped so pathological spreads stay
/// bounded; the backend further clamps spread to the layer.
fn dilate(values: &mut [f32], width: usize, height: usize, radius: usize, tmp: &mut Vec<f32>) {
    if radius == 0 || width == 0 || height == 0 {
        return;
    }
    ensure_len_f32(tmp, width * height);
    let mut deque: Vec<usize> = Vec::new();
    // Horizontal pass: values -> tmp.
    for y in 0..height {
        let row = y * width;
        sliding_max(
            width,
            radius,
            |x| values[row + x],
            |x, v| tmp[row + x] = v,
            &mut deque,
        );
    }
    // Vertical pass: tmp -> values.
    for x in 0..width {
        sliding_max(
            height,
            radius,
            |y| tmp[y * width + x],
            |y, v| values[y * width + x] = v,
            &mut deque,
        );
    }
}

/// Applies a drop shadow behind the surface's current content
/// (`offset`/`blur_sigma`/`spread` in physical pixels) using
/// caller-owned scratch buffers. Returns pixels processed.
pub(crate) fn apply_drop_shadow_scratch(
    surface: &mut RgbaSurface,
    color: ColorA,
    offset: (i64, i64),
    blur_sigma: f32,
    spread: f32,
    scratch: &mut ShadowScratch,
) -> u64 {
    let (width, height) = surface.pixel_dimensions();
    if width == 0 || height == 0 {
        return 0;
    }
    let n = width * height;
    ensure_len_f32(&mut scratch.silhouette, n);
    for (dst, pixel) in scratch.silhouette.iter_mut().zip(surface.pixels().iter()) {
        *dst = f32::from(pixel.a) / 255.0;
    }
    let spread_radius = if spread.is_finite() && spread > 0.0 {
        (spread.ceil() as usize).min(64)
    } else {
        0
    };
    let silhouette = &mut scratch.silhouette;
    let tmp = &mut scratch.tmp;
    dilate(silhouette, width, height, spread_radius, tmp);
    // Shift by the offset into the shifted buffer (edges fall
    // off), copying only the overlapping row spans.
    scratch.shifted.clear();
    scratch.shifted.resize(n, 0.0);
    for y in 0..height {
        let sy = y as i64 - offset.1;
        if sy < 0 || sy as usize >= height {
            continue;
        }
        let src_row = sy as usize * width;
        let dst_row = y * width;
        // x range where sx = x - offset.0 is inside [0, width).
        let x_lo = offset.0.max(0) as usize;
        let x_hi = (width as i64 + offset.0).min(width as i64).max(0) as usize;
        if x_lo >= x_hi {
            continue;
        }
        let src_lo = (x_lo as i64 - offset.0) as usize;
        let len = x_hi - x_lo;
        scratch.shifted[dst_row + x_lo..dst_row + x_hi]
            .copy_from_slice(&scratch.silhouette[src_row + src_lo..src_row + src_lo + len]);
    }
    blur_alpha_scratch(
        &mut scratch.shifted,
        width,
        height,
        blur_sigma,
        &mut scratch.tmp,
    );
    let tint = color.premultiplied();
    for (pixel, &cov) in surface.pixels_mut().iter_mut().zip(scratch.shifted.iter()) {
        let factor = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
        if factor == 0 {
            continue;
        }
        let shadow = tint.scaled(factor);
        *pixel = pixel.source_over(shadow);
    }
    n as u64
}

/// Composites a tinted, blurred coverage mask over the surface
/// (the elevation-shadow path inside layers) with a caller-owned
/// blur scratch.
#[allow(clippy::too_many_arguments)] // one call site; grouping would hide the geometry
pub(crate) fn composite_coverage_shadow_scratch(
    surface: &mut RgbaSurface,
    coverage: &mut [f32],
    mask_width: usize,
    mask_height: usize,
    origin_x: i64,
    origin_y: i64,
    color: ColorA,
    blur_sigma: f32,
    tmp: &mut Vec<f32>,
) -> u64 {
    if mask_width == 0 || mask_height == 0 {
        return 0;
    }
    blur_alpha_scratch(coverage, mask_width, mask_height, blur_sigma, tmp);
    let tint = color.premultiplied();
    let (surf_w, surf_h) = surface.pixel_dimensions();
    let pixels = surface.pixels_mut();
    let mut processed = 0u64;
    for row in 0..mask_height {
        let y = origin_y + row as i64;
        for col in 0..mask_width {
            let factor = (coverage[row * mask_width + col].clamp(0.0, 1.0) * 255.0).round() as u8;
            if factor == 0 {
                continue;
            }
            let x = origin_x + col as i64;
            if x < 0 || y < 0 {
                continue;
            }
            processed += 1;
            if (x as usize) < surf_w && (y as usize) < surf_h {
                let shadow = tint.scaled(factor);
                let idx = y as usize * surf_w + x as usize;
                pixels[idx] = pixels[idx].source_over(shadow);
            }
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
        let processed = apply_drop_shadow_scratch(
            &mut surface,
            ColorA::new(0, 0, 0, 128),
            (3, 2),
            1.0,
            0.0,
            &mut ShadowScratch::new(),
        );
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
    fn sliding_dilate_matches_naive_clamped_max() {
        // Deterministic pseudo-random field (LCG).
        let (w, h) = (13usize, 11usize);
        let mut state = 0x1234_5678u32;
        let mut next = move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as f32 / 255.0
        };
        let base: Vec<f32> = (0..w * h).map(|_| next()).collect();
        for radius in [1usize, 2, 5, 20] {
            let mut got = base.clone();
            let mut tmp = Vec::new();
            dilate(&mut got, w, h, radius, &mut tmp);
            // Naive separable clamped max as reference.
            let mut expected = base.clone();
            let mut pass = vec![0.0f32; w * h];
            for y in 0..h {
                for x in 0..w {
                    let mut best = 0.0f32;
                    for dx in -(radius as i64)..=(radius as i64) {
                        let sx = (x as i64 + dx).clamp(0, w as i64 - 1) as usize;
                        best = best.max(expected[y * w + sx]);
                    }
                    pass[y * w + x] = best;
                }
            }
            for y in 0..h {
                for x in 0..w {
                    let mut best = 0.0f32;
                    for dy in -(radius as i64)..=(radius as i64) {
                        let sy = (y as i64 + dy).clamp(0, h as i64 - 1) as usize;
                        best = best.max(pass[sy * w + x]);
                    }
                    expected[y * w + x] = best;
                }
            }
            assert_eq!(got, expected, "radius {radius}");
        }
    }

    #[test]
    fn transparent_content_casts_no_shadow() {
        let mut surface = RgbaSurface::new_transparent_physical(8, 8).unwrap();
        apply_drop_shadow_scratch(
            &mut surface,
            ColorA::new(0, 0, 0, 255),
            (2, 2),
            2.0,
            1.0,
            &mut ShadowScratch::new(),
        );
        assert!(
            surface
                .pixels()
                .iter()
                .all(|p| *p == Premultiplied::TRANSPARENT),
            "empty silhouette must stay empty"
        );
    }
}
