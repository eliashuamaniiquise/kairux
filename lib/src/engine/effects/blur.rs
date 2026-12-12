//! Separable Gaussian blur over premultiplied surfaces.
//!
//! Two 1-D passes (horizontal, then vertical) with a normalized
//! kernel of radius `ceil(3σ)` — O(w·h·r) instead of the naive
//! O(w·h·r²) 2-D convolution, with clamped-edge sampling.
//! Working in f32 premultiplied space and rounding once at the
//! end avoids the dark halos that blurring straight-alpha RGB
//! produces around translucent pixels.
//!
//! Limits (deliberate): sigma is clamped to
//! `0..=MAX_SIGMA_PHYSICAL` physical pixels and the kernel
//! radius to `MAX_RADIUS`, so a hostile sigma cannot turn a
//! frame into an unbounded CPU/memory sink. Sigma 0 (or
//! non-finite) is the identity.

use crate::core::Premultiplied;

use super::super::surface::RgbaSurface;

/// Maximum physical-pixel sigma honored by the filter.
pub(crate) const MAX_SIGMA_PHYSICAL: f32 = 64.0;
/// Maximum kernel radius (half-width) in pixels.
pub(crate) const MAX_RADIUS: usize = 192;

fn clamp_sigma(sigma: f32) -> f32 {
    if sigma.is_finite() {
        sigma.clamp(0.0, MAX_SIGMA_PHYSICAL)
    } else {
        0.0
    }
}

/// Normalized Gaussian kernel for `sigma` (already clamped by
/// the caller or not — this helper clamps again defensively).
pub(crate) fn gaussian_kernel(sigma: f32) -> Vec<f32> {
    let sigma = clamp_sigma(sigma);
    if sigma <= 0.0 {
        return vec![1.0];
    }
    let radius = ((sigma * 3.0).ceil() as usize).min(MAX_RADIUS);
    let mut kernel: Vec<f32> = (0..=radius)
        .map(|i| {
            let x = i as f32;
            (-x * x / (2.0 * sigma * sigma)).exp()
        })
        .collect();
    let total: f32 = kernel.iter().sum::<f32>() * 2.0 - kernel[0];
    for weight in &mut kernel {
        *weight /= total;
    }
    kernel
}

fn clamp_index(index: i64, max: usize) -> usize {
    index.clamp(0, max.saturating_sub(1) as i64) as usize
}

/// Blurs a single-channel coverage buffer in place (separable,
/// clamped edges). Used for shadow silhouettes.
pub(crate) fn blur_alpha(values: &mut [f32], width: usize, height: usize, sigma: f32) {
    if width == 0 || height == 0 || values.len() < width * height {
        return;
    }
    let kernel = gaussian_kernel(sigma);
    let radius = kernel.len() - 1;
    if radius == 0 {
        return;
    }
    let mut tmp = vec![0.0f32; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut acc = values[y * width + x] * kernel[0];
            for (i, &weight) in kernel.iter().enumerate().skip(1) {
                let offset = i as i64;
                acc += weight
                    * (values[y * width + clamp_index(x as i64 - offset, width)]
                        + values[y * width + clamp_index(x as i64 + offset, width)]);
            }
            tmp[y * width + x] = acc;
        }
    }
    for y in 0..height {
        for x in 0..width {
            let mut acc = tmp[y * width + x] * kernel[0];
            for (i, &weight) in kernel.iter().enumerate().skip(1) {
                let offset = i as i64;
                acc += weight
                    * (tmp[clamp_index(y as i64 - offset, height) * width + x]
                        + tmp[clamp_index(y as i64 + offset, height) * width + x]);
            }
            values[y * width + x] = acc;
        }
    }
}

/// Gaussian-blurs a premultiplied surface in place. `sigma` is
/// in physical pixels; 0/non-finite leaves it untouched.
pub(crate) fn gaussian_blur(surface: &mut RgbaSurface, sigma: f32) {
    let (width, height) = surface.pixel_dimensions();
    if width == 0 || height == 0 {
        return;
    }
    let kernel = gaussian_kernel(sigma);
    let radius = kernel.len() - 1;
    if radius == 0 {
        return;
    }
    let clamp255 = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    let source = surface.pixels().to_vec();
    let mut tmp = vec![[0.0f32; 4]; width * height];
    // Horizontal pass into f32 premultiplied space.
    for y in 0..height {
        for x in 0..width {
            let mut acc = [0.0f32; 4];
            let add = |acc: &mut [f32; 4], pixel: Premultiplied, weight: f32| {
                acc[0] += f32::from(pixel.r) * weight;
                acc[1] += f32::from(pixel.g) * weight;
                acc[2] += f32::from(pixel.b) * weight;
                acc[3] += f32::from(pixel.a) * weight;
            };
            add(&mut acc, source[y * width + x], kernel[0]);
            for (i, &weight) in kernel.iter().enumerate().skip(1) {
                let offset = i as i64;
                add(
                    &mut acc,
                    source[y * width + clamp_index(x as i64 - offset, width)],
                    weight,
                );
                add(
                    &mut acc,
                    source[y * width + clamp_index(x as i64 + offset, width)],
                    weight,
                );
            }
            tmp[y * width + x] = acc;
        }
    }
    // Vertical pass back into the surface (single rounding).
    let pixels = surface.pixels_mut();
    for y in 0..height {
        for x in 0..width {
            let mut acc = tmp[y * width + x].map(|v| v * kernel[0]);
            for (i, &weight) in kernel.iter().enumerate().skip(1) {
                let offset = i as i64;
                let up = tmp[clamp_index(y as i64 - offset, height) * width + x];
                let down = tmp[clamp_index(y as i64 + offset, height) * width + x];
                for channel in 0..4 {
                    acc[channel] += (up[channel] + down[channel]) * weight;
                }
            }
            pixels[y * width + x] = Premultiplied::new(
                clamp255(acc[0]),
                clamp255(acc[1]),
                clamp255(acc[2]),
                clamp255(acc[3]),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ColorA;

    fn solid(width: usize, height: usize, color: ColorA) -> RgbaSurface {
        let mut surface = RgbaSurface::new_transparent_physical(width, height).unwrap();
        let premult = color.premultiplied();
        for pixel in surface.pixels_mut() {
            *pixel = premult;
        }
        surface
    }

    #[test]
    fn kernel_is_normalized_and_symmetric() {
        let kernel = gaussian_kernel(2.0);
        let total: f32 = kernel.iter().sum::<f32>() * 2.0 - kernel[0];
        assert!((total - 1.0).abs() < 1e-6, "kernel energy = {total}");
        assert_eq!(kernel.len(), 7); // radius ceil(3*2) = 6
        assert!(kernel.windows(2).all(|w| w[0] > w[1]), "center-heavy");
    }

    #[test]
    fn sigma_zero_and_non_finite_are_identity() {
        let mut surface = solid(5, 5, ColorA::new(200, 100, 50, 128));
        let before = surface.pixels().to_vec();
        gaussian_blur(&mut surface, 0.0);
        gaussian_blur(&mut surface, f32::NAN);
        gaussian_blur(&mut surface, f32::INFINITY);
        assert_eq!(surface.pixels(), before.as_slice());
    }

    #[test]
    fn uniform_image_is_unchanged_by_blur() {
        // Energy conservation: a flat field blurs to itself.
        let mut surface = solid(16, 16, ColorA::new(90, 160, 220, 200));
        gaussian_blur(&mut surface, 3.0);
        for pixel in surface.pixels() {
            let straight = pixel.to_color_a();
            assert!((i32::from(straight.r) - 90).abs() <= 1, "{pixel:?}");
            assert!((i32::from(straight.a) - 200).abs() <= 1, "{pixel:?}");
        }
    }

    #[test]
    fn impulse_spreads_symmetrically_without_halo() {
        // Single white pixel on transparent black: after blur the
        // center keeps the most alpha, the field stays symmetric,
        // and no channel exceeds its alpha (premultiplied sanity).
        let mut surface = RgbaSurface::new_transparent_physical(9, 9).unwrap();
        surface.set_premult(4, 4, Premultiplied::from_rgb(crate::Color(255, 255, 255)));
        gaussian_blur(&mut surface, 1.5);
        let center = surface.premult_at(4, 4);
        // 2-D center weight is kernel[0]^2 (~0.27^2 for sigma
        // 1.5), so alpha lands near 18: spread, but not flat.
        assert!(
            center.a >= 10 && center.a <= 40,
            "center alpha = {}",
            center.a
        );
        assert!(
            center.a > surface.premult_at(3, 4).a,
            "center dominates neighbors"
        );
        assert_eq!(surface.premult_at(3, 4), surface.premult_at(5, 4));
        assert_eq!(surface.premult_at(4, 3), surface.premult_at(4, 5));
        assert_eq!(surface.premult_at(3, 3), surface.premult_at(5, 5));
        for pixel in surface.pixels() {
            assert!(pixel.r <= pixel.a && pixel.g <= pixel.a && pixel.b <= pixel.a);
        }
        // Far corner: untouched transparent.
        assert_eq!(surface.premult_at(0, 0), Premultiplied::TRANSPARENT);
    }

    #[test]
    fn blur_alpha_preserves_flat_field() {
        let mut values = vec![0.5f32; 8 * 8];
        blur_alpha(&mut values, 8, 8, 2.0);
        assert!(values.iter().all(|v| (v - 0.5).abs() < 1e-5));
    }
}
