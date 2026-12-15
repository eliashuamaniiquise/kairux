//! Pintado de primitivas y de texto sobre una `Surface`.
//!
//! Painter no conoce vistas ni widgets y no administra estado
//! de interacción. Recibe la superficie y el `FontManager`
//! persistente de `Frame` por referencia: no crea instancias
//! nuevas ni altera la caché, la calidad, el kerning, el
//! hinting, la gamma ni la fase subpíxel, que siguen viviendo
//! en Typography.

use crate::typography::{FontManager, FontManagerError, Gamma, LayoutConfig, TextWrap};
use crate::{Color, FontFamily, TextStyle};

use super::surface::{Clip, Surface, scaled_coord, scaled_size};
use crate::core::Transform2D;

/// Physical-space form of a logical render transform:
/// `S(density) ∘ t ∘ S(1/density)`, mapping layout-physical
/// pixels to device-physical pixels. Returns `None` when the
/// transform is singular or non-finite (callers paint nothing).
pub(super) fn physical_transform(t: Transform2D, density: f32) -> Option<Transform2D> {
    if !t.is_finite() || t.determinant() == 0.0 {
        return None;
    }
    let d = if density > 0.0 && density.is_finite() {
        density
    } else {
        1.0
    };
    Some(
        Transform2D::from_scale(d, d)
            .concat(t)
            .concat(Transform2D::from_scale(1.0 / d, 1.0 / d)),
    )
}

/// Primitivas de pintado sin estado propio.
pub(super) struct Painter;

/// Solicitud de pintado de un texto; agrupa los parámetros que
/// viajan juntos desde `Content::Typography` hasta el motor.
pub(super) struct TypographyPaint<'a> {
    pub(super) x: i128,
    pub(super) y: i128,
    pub(super) value: &'a str,
    pub(super) color: Color,
    pub(super) family: &'a FontFamily,
    pub(super) style: &'a TextStyle,
    pub(super) clip: Clip,
    pub(super) wrap: crate::typography::TextWrap,
    pub(super) align: crate::typography::TextAlign,
    /// Ancho lógico interior asignado (para wrapping coherente
    /// con la medición).
    pub(super) max_width: Option<f32>,
    /// Layout→device render transform (identity = axis-aligned
    /// fast path, unchanged).
    pub(super) transform: Transform2D,
    /// Exact rotated clip regions (rect, device→local inverse)
    /// from the effective clip stack (REN-05).
    pub(super) rotated_clips: &'a [(crate::core::Rect, Transform2D)],
}

/// Exact rotated-clip test for one device pixel (physical px):
/// the pixel center in logical coordinates must lie inside
/// every rotated rect after inverse mapping.
pub(super) fn rotated_clips_allow(
    rotated: &[(crate::core::Rect, Transform2D)],
    phys_x: f32,
    phys_y: f32,
    density: f32,
) -> bool {
    if rotated.is_empty() {
        return true;
    }
    let d = if density > 0.0 && density.is_finite() {
        density
    } else {
        1.0
    };
    let logical = crate::core::Point::new(phys_x / d, phys_y / d);
    rotated.iter().all(|(rect, inverse)| {
        let local = inverse.map_point(logical);
        local.x >= rect.x
            && local.y >= rect.y
            && local.x < rect.x + rect.width
            && local.y < rect.y + rect.height
    })
}

#[derive(Clone, Copy)]
pub(super) struct RoundedRect {
    pub(super) x: i128,
    pub(super) y: i128,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) radius: usize,
}

impl RoundedRect {
    pub(super) fn inset(self) -> Self {
        Self {
            x: self.x + 1,
            y: self.y + 1,
            width: self.width - 2,
            height: self.height - 2,
            radius: self.radius.saturating_sub(1),
        }
    }
}

impl Painter {
    pub(super) fn draw_image(
        surface: &mut Surface,
        image: crate::widgets::RgbImage,
        clip: Clip,
        rect: RoundedRect,
        opacity: u8,
        transform: Transform2D,
        rotated_clips: &[(crate::core::Rect, Transform2D)],
    ) {
        if opacity == 0 {
            return;
        }
        if !transform.is_identity() {
            Self::draw_image_transformed(
                surface,
                image,
                clip,
                rect,
                opacity,
                transform,
                rotated_clips,
            );
            return;
        }
        let density = surface.density();
        let x = scaled_coord(rect.x, density);
        let y = scaled_coord(rect.y, density);
        let width = scaled_size(rect.width, density);
        let height = scaled_size(rect.height, density);
        let (surface_width, surface_height) = surface.pixel_dimensions();
        let Some(clip) = clip
            .scaled_f32(density)
            .clamped(surface_width, surface_height)
            .intersect(x, y, width, height)
        else {
            return;
        };
        let radius = scaled_size(rect.radius, density)
            .min(width / 2)
            .min(height / 2) as f64;
        let scale = (width as f64 / image.width as f64).max(height as f64 / image.height as f64);
        let offset_x = (image.width as f64 - width as f64 / scale) / 2.0;
        let offset_y = (image.height as f64 - height as f64 / scale) / 2.0;
        for row in clip.top..clip.bottom {
            let dy = (row as i128 - y) as usize;
            let source_y = ((dy as f64 + 0.5) / scale + offset_y) as usize;
            let edge_y = dy.min(height - 1 - dy) as f64 + 0.5;
            for column in clip.left..clip.right {
                if !rotated_clips_allow(
                    rotated_clips,
                    column as f32 + 0.5,
                    row as f32 + 0.5,
                    density,
                ) {
                    continue;
                }
                let dx = (column as i128 - x) as usize;
                let edge_x = dx.min(width - 1 - dx) as f64 + 0.5;
                let corner_x = (radius - edge_x).max(0.0);
                let corner_y = (radius - edge_y).max(0.0);
                if corner_x * corner_x + corner_y * corner_y > radius * radius {
                    continue;
                }
                let source_x = ((dx as f64 + 0.5) / scale + offset_x) as usize;
                let start = (source_y.min(image.height - 1) * image.width
                    + source_x.min(image.width - 1))
                    * 3;
                let rgb = &image.pixels[start..start + 3];
                let color = Color(rgb[0], rgb[1], rgb[2]);
                if opacity == 255 {
                    *surface.pixel_mut(column, row) = color;
                } else {
                    surface.blend(column, row, color, opacity);
                }
            }
        }
    }

    /// Transformed image sampling (M06.2): coverage is evaluated
    /// by inverse-mapping each device pixel into layout space,
    /// where the cover fit and corner radius apply exactly as
    /// in the axis-aligned path. Singular/non-finite transforms
    /// paint nothing.
    #[allow(clippy::too_many_arguments)]
    fn draw_image_transformed(
        surface: &mut Surface,
        image: crate::widgets::RgbImage,
        clip: Clip,
        rect: RoundedRect,
        opacity: u8,
        transform: Transform2D,
        rotated_clips: &[(crate::core::Rect, Transform2D)],
    ) {
        let density = surface.density();
        let Some(fwd) = physical_transform(transform, density) else {
            return;
        };
        let Some(inv) = fwd.inverse() else {
            return;
        };
        let x = scaled_coord(rect.x, density) as f32;
        let y = scaled_coord(rect.y, density) as f32;
        let width = scaled_size(rect.width, density);
        let height = scaled_size(rect.height, density);
        if width == 0 || height == 0 {
            return;
        }
        let (surface_width, surface_height) = surface.pixel_dimensions();
        let dev_clip = clip
            .scaled_f32(density)
            .clamped(surface_width, surface_height);
        let corners = [
            fwd.map_point(crate::core::Point::new(x, y)),
            fwd.map_point(crate::core::Point::new(x + width as f32, y)),
            fwd.map_point(crate::core::Point::new(x + width as f32, y + height as f32)),
            fwd.map_point(crate::core::Point::new(x, y + height as f32)),
        ];
        let min_x = corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let max_x = corners
            .iter()
            .map(|p| p.x)
            .fold(f32::NEG_INFINITY, f32::max);
        let min_y = corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let max_y = corners
            .iter()
            .map(|p| p.y)
            .fold(f32::NEG_INFINITY, f32::max);
        if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
            return;
        }
        let Some(area) = dev_clip.intersect(
            min_x.floor() as i128,
            min_y.floor() as i128,
            (max_x.ceil() - min_x.floor()).max(0.0) as usize,
            (max_y.ceil() - min_y.floor()).max(0.0) as usize,
        ) else {
            return;
        };
        let radius = scaled_size(rect.radius, density)
            .min(width / 2)
            .min(height / 2) as f64;
        let scale = (width as f64 / image.width as f64).max(height as f64 / image.height as f64);
        let offset_x = (image.width as f64 - width as f64 / scale) / 2.0;
        let offset_y = (image.height as f64 - height as f64 / scale) / 2.0;
        for row in area.top..area.bottom {
            for column in area.left..area.right {
                if !rotated_clips_allow(
                    rotated_clips,
                    column as f32 + 0.5,
                    row as f32 + 0.5,
                    density,
                ) {
                    continue;
                }
                let layout = inv.map_point(crate::core::Point::new(
                    column as f32 + 0.5,
                    row as f32 + 0.5,
                ));
                let local_x = layout.x - x;
                let local_y = layout.y - y;
                if local_x < 0.0
                    || local_y < 0.0
                    || local_x >= width as f32
                    || local_y >= height as f32
                {
                    continue;
                }
                let edge_x = (local_x.min(width as f32 - 1.0 - local_x) + 0.5).max(0.0) as f64;
                let edge_y = (local_y.min(height as f32 - 1.0 - local_y) + 0.5).max(0.0) as f64;
                let corner_x = (radius - edge_x).max(0.0);
                let corner_y = (radius - edge_y).max(0.0);
                if corner_x * corner_x + corner_y * corner_y > radius * radius {
                    continue;
                }
                let source_x = (((local_x as f64) + 0.5) / scale + offset_x) as usize;
                let source_y = (((local_y as f64) + 0.5) / scale + offset_y) as usize;
                let start = (source_y.min(image.height - 1) * image.width
                    + source_x.min(image.width - 1))
                    * 3;
                let rgb = &image.pixels[start..start + 3];
                let color = Color(rgb[0], rgb[1], rgb[2]);
                if opacity == 255 {
                    *surface.pixel_mut(column, row) = color;
                } else {
                    surface.blend(column, row, color, opacity);
                }
            }
        }
    }
    pub(super) fn shadow(
        surface: &mut Surface,
        clip: Clip,
        (x, y): (i128, i128),
        (width, height): (usize, usize),
        radius: usize,
        depth: u8,
    ) {
        let density = surface.density();
        let clip = clip
            .scaled_f32(density)
            .clamped(surface.pixel_dimensions().0, surface.pixel_dimensions().1);
        let x = scaled_coord(x, density);
        let y = scaled_coord(y, density);
        let width = scaled_size(width, density);
        let height = scaled_size(height, density);
        let radius = scaled_size(radius, density);
        let offset = scaled_size(usize::from(depth), density);
        let spread = offset * 2;
        let Some(shadow) = clip.intersect(
            x - spread as i128,
            y + offset as i128 - spread as i128,
            width.saturating_add(spread * 2),
            height.saturating_add(spread * 2),
        ) else {
            return;
        };
        let half_width = width as f64 / 2.0;
        let half_height = height as f64 / 2.0;
        let left_edge =
            (x + radius as i128).clamp(shadow.left as i128, shadow.right as i128) as usize;
        let right_edge = (x + width.saturating_sub(radius) as i128)
            .clamp(shadow.left as i128, shadow.right as i128) as usize;
        let radius = radius as f64;
        let peak = 24.0 + f64::from(depth).min(16.0) * 3.0;
        let inverse_spread = (spread as f64).recip();
        for row in shadow.top..shadow.bottom {
            let local_y = (row as i128 - y) as f64 + 0.5;
            let dy = (local_y - half_height - offset as f64).abs() - half_height + radius;
            // El tramo central queda detrás del fondo opaco de la tarjeta.
            let (left_end, right_start) = if (0.0..height as f64).contains(&local_y) {
                (left_edge, right_edge)
            } else {
                (shadow.right, shadow.right)
            };
            for column in (shadow.left..left_end).chain(right_start..shadow.right) {
                let local_x = (column as i128 - x) as f64 + 0.5;
                let dx = (local_x - half_width).abs() - half_width + radius;
                let corner = if dx > 0.0 && dy > 0.0 {
                    (dx * dx + dy * dy).sqrt()
                } else {
                    dx.max(dy)
                };
                let opacity = (1.0 - (corner - radius).max(0.0) * inverse_spread).max(0.0);
                let coverage = (opacity * opacity * peak) as u8;
                if coverage > 0 {
                    surface.blend(column, row, Color(0, 15, 11), coverage);
                }
            }
        }
    }

    pub(super) fn paint_surface(
        surface: &mut Surface,
        clip: Clip,
        RoundedRect {
            x,
            y,
            width,
            height,
            radius,
        }: RoundedRect,
        (top, bottom): (Color, Color),
    ) {
        let density = surface.density();
        let clip = clip
            .scaled_f32(density)
            .clamped(surface.pixel_dimensions().0, surface.pixel_dimensions().1);
        let x = scaled_coord(x, density);
        let y = scaled_coord(y, density);
        let width = scaled_size(width, density);
        let height = scaled_size(height, density);
        let radius = scaled_size(radius, density).min(width / 2).min(height / 2);
        // El clip y la geometría pueden redondearse a píxeles distintos.
        let Some(clip) = clip.intersect(x, y, width, height) else {
            return;
        };
        if radius == 0 && top == bottom {
            surface.fill_pixels(clip, top);
            return;
        }
        let r = radius as f64;
        for row in clip.top..clip.bottom {
            let dy = (row as i128 - y) as usize;
            let color = if top == bottom {
                top
            } else {
                top.mix(
                    bottom,
                    (dy as u128 * 255 / height.saturating_sub(1).max(1) as u128) as u8,
                )
            };
            let distance = dy.min(height - 1 - dy) as f64 + 0.5;
            let vertical = (r - distance).max(0.0);
            let inset = r - (r * r - vertical * vertical).sqrt();
            let edge = inset.floor() as i128;
            let left = x + edge;
            let right = x + width as i128 - 1 - edge;
            let coverage = ((1.0 - inset.fract()) * 255.0).round() as u8;
            if inset.fract() != 0.0 {
                for column in [left, right] {
                    if let Ok(column) = usize::try_from(column)
                        && clip.contains(column, row)
                    {
                        surface.blend(column, row, color, coverage);
                    }
                }
                if let Some(span) =
                    clip.intersect(left + 1, row as i128, (right - left - 1).max(0) as usize, 1)
                {
                    surface.fill_pixels(span, color);
                }
            } else if let Some(span) =
                clip.intersect(left, row as i128, (right - left + 1) as usize, 1)
            {
                surface.fill_pixels(span, color);
            }
        }
    }

    pub(super) fn draw_typography(
        surface: &mut Surface,
        fonts: &mut FontManager,
        paint: TypographyPaint<'_>,
    ) -> Result<(), FontManagerError> {
        let TypographyPaint {
            x,
            y,
            value,
            color,
            family,
            style,
            clip,
            wrap,
            align,
            max_width,
            transform,
            rotated_clips,
        } = paint;
        // El clip lógico pasa una sola vez a píxeles físicos y el
        // layout recibe la densidad una sola vez: el tamaño del
        // estilo es lógico y `LayoutConfig::density` produce el
        // tamaño físico, los avances y la fase subpíxel.
        let density = surface.density();
        let clip = clip
            .scaled_f32(density)
            .clamped(surface.pixel_dimensions().0, surface.pixel_dimensions().1);
        let mut config = LayoutConfig::new().density(density).wrap(wrap).align(align);
        if wrap != TextWrap::None
            && let Some(width) = max_width
            && width > 0.0
        {
            config = config.max_width(width);
        }
        let managed = fonts.layout(family, value, style, &config)?;

        let origin_x = scaled_coord(x, density);
        let origin_y = scaled_coord(y, density);

        let gamma = fonts.gamma_mode();

        for line in &managed.layout.lines {
            for positioned in &line.glyphs {
                // La fase ya viene horneada en la máscara: se
                // dibuja en la posición entera cuantizada, sin
                // volver a sumar el desplazamiento subpíxel.
                let glyph = fonts.glyph_ref_at(
                    positioned.font_id,
                    positioned.id,
                    managed.layout.font_size,
                    positioned.position.offset,
                )?;
                let left = origin_x
                    + i128::from(positioned.position.x)
                    + i128::from(glyph.metrics().bearing_x);
                let top = origin_y + i128::from(positioned.position.y)
                    - i128::from(glyph.metrics().bearing_y);
                if transform.is_identity() {
                    if let Some(area) = clip.intersect(left, top, glyph.width(), glyph.height()) {
                        for row in area.top..area.bottom {
                            let offset = (row as i128 - top) as usize * glyph.width();
                            for column in area.left..area.right {
                                if !rotated_clips_allow(
                                    rotated_clips,
                                    column as f32 + 0.5,
                                    row as f32 + 0.5,
                                    density,
                                ) {
                                    continue;
                                }
                                let coverage =
                                    glyph.coverage()[offset + (column as i128 - left) as usize];
                                if coverage > 0 {
                                    {
                                        let target = surface.pixel_mut(column, row);
                                        let [r, g, b] = Gamma::blend_rgb(
                                            [target.0, target.1, target.2],
                                            [color.0, color.1, color.2],
                                            coverage,
                                            gamma,
                                        );
                                        *target = Color(r, g, b);
                                    }
                                }
                            }
                        }
                    }
                } else if let (Some(fwd), Some(inv)) = (
                    physical_transform(transform, density),
                    physical_transform(transform, density).and_then(|t| t.inverse()),
                ) {
                    // Transformed sampling (M06.2): device pixels
                    // in the glyph quad's transformed bounds are
                    // inverse-mapped into glyph space; coverage is
                    // nearest-sampled from the rasterized mask.
                    let (gw, gh) = (glyph.width(), glyph.height());
                    let corners = [
                        fwd.map_point(crate::core::Point::new(left as f32, top as f32)),
                        fwd.map_point(crate::core::Point::new(
                            (left + gw as i128) as f32,
                            top as f32,
                        )),
                        fwd.map_point(crate::core::Point::new(
                            (left + gw as i128) as f32,
                            (top + gh as i128) as f32,
                        )),
                        fwd.map_point(crate::core::Point::new(
                            left as f32,
                            (top + gh as i128) as f32,
                        )),
                    ];
                    let min_x = corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
                    let max_x = corners
                        .iter()
                        .map(|p| p.x)
                        .fold(f32::NEG_INFINITY, f32::max);
                    let min_y = corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
                    let max_y = corners
                        .iter()
                        .map(|p| p.y)
                        .fold(f32::NEG_INFINITY, f32::max);
                    if min_x.is_finite()
                        && max_x.is_finite()
                        && min_y.is_finite()
                        && max_y.is_finite()
                    {
                        let Some(area) = clip.intersect(
                            min_x.floor() as i128,
                            min_y.floor() as i128,
                            (max_x.ceil() - min_x.floor()).max(0.0) as usize,
                            (max_y.ceil() - min_y.floor()).max(0.0) as usize,
                        ) else {
                            continue;
                        };
                        for row in area.top..area.bottom {
                            for column in area.left..area.right {
                                let layout = inv.map_point(crate::core::Point::new(
                                    column as f32 + 0.5,
                                    row as f32 + 0.5,
                                ));
                                let gx = layout.x - left as f32;
                                let gy = layout.y - top as f32;
                                if gx < 0.0 || gy < 0.0 || gx >= gw as f32 || gy >= gh as f32 {
                                    continue;
                                }
                                if !rotated_clips_allow(
                                    rotated_clips,
                                    column as f32 + 0.5,
                                    row as f32 + 0.5,
                                    density,
                                ) {
                                    continue;
                                }
                                let coverage = glyph.coverage()[gy as usize * gw + gx as usize];
                                if coverage > 0 {
                                    let target = surface.pixel_mut(column, row);
                                    let [r, g, b] = Gamma::blend_rgb(
                                        [target.0, target.1, target.2],
                                        [color.0, color.1, color.2],
                                        coverage,
                                        gamma,
                                    );
                                    *target = Color(r, g, b);
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }
}
