//! Recorrido de composición: consume el resultado de Layout
//! y coordina Painter, clipping, scroll y el registro de
//! áreas interactivas.
//!
//! El compositor no es propietario permanente del estado de
//! entrada: recibe préstamos disjuntos a los campos de
//! `Frame` (superficie, `FontManager`, áreas hit/scroll y
//! offsets) solo durante un render. `pressed` se pasa por
//! valor porque el recorrido lo consulta pero nunca lo muta.

use std::collections::HashMap;

use crate::typography::{FontManager, FontManagerError};
use crate::{Color, Content, ScrollId};

use super::frame::{HitArea, ScrollArea, TextHitArea};
use super::layout::Layout;
use super::painter::{Painter, RoundedRect, TypographyPaint};
use super::surface::{Clip, Surface};

/// Contexto de composición para un único recorrido de pintado.
pub(super) struct Compositor<'a> {
    pub(super) surface: &'a mut Surface,
    pub(super) fonts: &'a mut FontManager,
    pub(super) hit_areas: &'a mut Vec<HitArea>,
    pub(super) scroll_areas: &'a mut Vec<ScrollArea>,
    pub(super) scroll_offsets: &'a mut HashMap<ScrollId, usize>,
    pub(super) text_areas: &'a mut Vec<TextHitArea>,
    pub(super) pressed: Option<crate::ButtonId>,
}

impl Compositor<'_> {
    pub(super) fn paint(
        &mut self,
        layout: &Layout<'_>,
        x: i128,
        y: i128,
        clip: Clip,
    ) -> Result<(), FontManagerError> {
        let Some(bounds) = clip.intersect(x, y, layout.width, layout.height) else {
            return Ok(());
        };
        if let Some(top) = layout.view.background {
            let pressed = layout.view.button.is_some() && layout.view.button == self.pressed;
            let overlay = layout.view.pressed_overlay.filter(|_| pressed);
            let tint = |color: Color| {
                overlay.map_or(color, |(overlay, coverage)| color.mix(overlay, coverage))
            };
            let radius = layout
                .view
                .radius
                .min(layout.width / 2)
                .min(layout.height / 2);
            let depth = if pressed {
                layout.view.elevation / 2
            } else {
                layout.view.elevation
            };
            if depth > 0 {
                Painter::shadow(
                    self.surface,
                    clip,
                    (x, y),
                    (layout.width, layout.height),
                    radius,
                    depth,
                );
            }

            let bottom = tint(layout.view.gradient_end.unwrap_or(top));
            let top = tint(top);
            let surface = RoundedRect {
                x,
                y,
                width: layout.width,
                height: layout.height,
                radius,
            };
            if let Some(outline) = layout.view.outline {
                Painter::paint_surface(self.surface, bounds, surface, (outline, outline));
                if layout.width > 2 && layout.height > 2 {
                    let inner = surface.inset();
                    if let Some(inside) =
                        bounds.intersect(inner.x, inner.y, inner.width, inner.height)
                    {
                        Painter::paint_surface(self.surface, inside, inner, (top, bottom));
                    }
                }
            } else {
                Painter::paint_surface(self.surface, bounds, surface, (top, bottom));
            }
        }
        if let Some(id) = layout.view.button {
            self.hit_areas.push(HitArea { id, clip: bounds });
        }
        let content_x = x + layout.view.padding as i128;
        let content_y = y + layout.view.padding as i128;
        match &layout.view.content {
            Content::Image(image, _, _, opacity) => {
                let inset = layout.view.padding.saturating_mul(2);
                Painter::draw_image(self.surface, *image, bounds, RoundedRect {
                    x: content_x, y: content_y,
                    width: layout.width.saturating_sub(inset),
                    height: layout.height.saturating_sub(inset),
                    radius: layout.view.radius,
                }, *opacity);
            }
            Content::Typography {
                value,
                color,
                style,
                family,
                wrap,
                align,
            } => {
                let inner_width = layout
                    .width
                    .saturating_sub(layout.view.padding.saturating_mul(2));
                Painter::draw_typography(
                    self.surface,
                    self.fonts,
                    TypographyPaint {
                        x: content_x,
                        y: content_y,
                        value,
                        color: *color,
                        family,
                        style,
                        clip,
                        wrap: *wrap,
                        align: *align,
                        max_width: Some(inner_width as f32),
                    },
                )?;
            }
            Content::Scroll(id, _) => {
                let inset = layout.view.padding.saturating_mul(2);
                let width = layout.width.saturating_sub(inset);
                let height = layout.height.saturating_sub(inset);
                if let Some(viewport) = bounds.intersect(content_x, content_y, width, height) {
                    let (offset_x, _, child) = &layout.children[0];
                    let max_offset = child.height.saturating_sub(height);
                    let offset = self
                        .scroll_offsets
                        .get(id)
                        .copied()
                        .unwrap_or(0)
                        .min(max_offset);
                    if offset == 0 {
                        self.scroll_offsets.remove(id);
                    } else {
                        self.scroll_offsets.insert(*id, offset);
                    }
                    self.scroll_areas.push(ScrollArea {
                        id: *id,
                        clip: viewport,
                        max_offset,
                    });
                    let child_x = content_x + *offset_x as i128;
                    let visible_width = width.min(layout.view.content_max_width.unwrap_or(width));
                    if let Some(content_clip) =
                        viewport.intersect(child_x, content_y, visible_width, height)
                    {
                        self.paint(child, child_x, content_y - offset as i128, content_clip)?;
                    }
                }
            }
            Content::TextField {
                text,
                color,
                placeholder,
                style,
                family,
                selection,
                cursor,
                scroll_x,
                placeholder_color,
                selection_color,
                cursor_color,
            } => {
                let inset = layout.view.padding.saturating_mul(2);
                let inner_w = layout.width.saturating_sub(inset) as f32;
                let inner_h = layout.height.saturating_sub(inset);
                let shown: &str = if text.is_empty() {
                    placeholder.as_deref().unwrap_or("")
                } else {
                    text
                };
                let pos_of = |offset: usize| -> f32 {
                    let mut best = 0.0f32;
                    for &(byte, x) in &layout.text_positions {
                        if byte <= offset {
                            best = x;
                        } else {
                            break;
                        }
                    }
                    best
                };
                let text_w = layout
                    .text_positions
                    .last()
                    .map(|&(_, x)| x)
                    .unwrap_or(0.0);
                // Scroll horizontal efectivo: clamp al rango y
                // ajuste para mantener el cursor visible.
                let max_scroll = (text_w - inner_w).max(0.0);
                let mut eff = (*scroll_x as f32).clamp(0.0, max_scroll);
                if let Some(cursor_offset) = cursor {
                    let cx = pos_of(*cursor_offset);
                    if cx < eff {
                        eff = cx;
                    } else if cx >= eff + inner_w {
                        eff = cx - inner_w + 1.0;
                    }
                    eff = eff.clamp(0.0, max_scroll);
                }
                let eff_i = eff as i128;
                // Fondo de selección (antes del texto).
                if selection.1 > selection.0 {
                    let x0 = content_x + pos_of(selection.0) as i128 - eff_i;
                    let x1 = content_x + pos_of(selection.1) as i128 - eff_i;
                    if x1 > x0 {
                        Painter::paint_surface(
                            self.surface,
                            bounds,
                            RoundedRect {
                                x: x0,
                                y: content_y,
                                width: (x1 - x0) as usize,
                                height: inner_h,
                                radius: 0,
                            },
                            (*selection_color, *selection_color),
                        );
                    }
                }
                // Hit-testing tipográfico (posiciones absolutas).
                if let Some(id) = layout.view.button {
                    let positions = layout
                        .text_positions
                        .iter()
                        .map(|&(byte, x)| (byte, content_x + x as i128 - eff_i))
                        .collect();
                    self.text_areas.push(TextHitArea { id, positions });
                }
                Painter::draw_typography(
                    self.surface,
                    self.fonts,
                    TypographyPaint {
                        x: content_x - eff_i,
                        y: content_y,
                        value: shown,
                        color: if text.is_empty() {
                            *placeholder_color
                        } else {
                            *color
                        },
                        family,
                        style,
                        clip: bounds,
                        wrap: crate::typography::TextWrap::None,
                        align: crate::typography::TextAlign::Start,
                        max_width: None,
                    },
                )?;
                // Cursor (sobre texto y selección).
                if let Some(cursor_offset) = cursor {
                    let cx = content_x + pos_of(*cursor_offset) as i128 - eff_i;
                    Painter::paint_surface(
                        self.surface,
                        bounds,
                        RoundedRect {
                            x: cx,
                            y: content_y,
                            width: 1,
                            height: inner_h,
                            radius: 0,
                        },
                        (*cursor_color, *cursor_color),
                    );
                }
            }
            Content::Box { .. } | Content::Reveal(..) => {
                let (dx, dy, child) = &layout.children[0];
                self.paint(
                    child,
                    content_x + *dx as i128,
                    content_y + *dy as i128,
                    bounds,
                )?;
            }
            Content::Stack(..) => {
                for (dx, dy, child) in &layout.children {
                    self.paint(
                        child,
                        content_x + *dx as i128,
                        content_y + *dy as i128,
                        clip,
                    )?;
                }
            }
        }

        Ok(())
    }
}
