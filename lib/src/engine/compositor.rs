//! Composition walk: consumes the Layout result and emits a
//! `DisplayList` (it no longer rasterizes onto the surface),
//! while still registering the interactive areas.
//!
//! Paint order, clipping and scroll are the same as when it
//! painted directly: the list's clip stack (PushClip/PopClip)
//! reproduces the clips this walk used to pass to Painter —
//! PushClip in Box/Reveal (the node's `bounds`), in a Scroll's
//! visible content and in a TextField's content (its
//! `bounds`); everything else inherits the ancestor clip, as
//! before. Interaction info (hit areas, scroll areas, offsets)
//! is still registered here because it is Layout output, not
//! backend output.

use std::collections::HashMap;

use crate::core::Rect;
use crate::{Color, Content, ScrollId};

use super::canvas::Canvas;
use super::commands::DrawCommand;
use super::display_list::DisplayList;
use super::frame::{HitArea, ScrollArea, TextHitArea};
use super::layout::Layout;
use super::painter::RoundedRect;
use super::surface::Clip;

/// Composition context for a single walk: emits commands into
/// the list and registers interactive areas.
pub(super) struct Compositor<'list> {
    pub(super) list: &'list mut DisplayList,
    pub(super) semantics: &'list mut Vec<crate::widgets::SemanticsNode>,
    pub(super) hit_areas: &'list mut Vec<HitArea>,
    pub(super) scroll_areas: &'list mut Vec<ScrollArea>,
    pub(super) scroll_offsets: &'list mut HashMap<ScrollId, usize>,
    pub(super) text_areas: &'list mut Vec<TextHitArea>,
    pub(super) pressed: Option<crate::ButtonId>,
}

impl<'list> Compositor<'list> {
    pub(super) fn paint(&mut self, layout: &Layout<'_>, x: i128, y: i128, clip: Clip) {
        let Some(bounds) = clip.intersect(x, y, layout.width, layout.height) else {
            return;
        };
        // Visual effects wrap the whole subtree (background,
        // content and children) in an offscreen layer. Layout
        // and hit areas registered below are untouched: effects
        // never enlarge the interactive area. Identity options
        // (the default) emit nothing and cost nothing.
        let layer_options = layout
            .view
            .layer_options
            .filter(|options| !options.is_identity());
        let node_rect = Rect::new(
            x as f32,
            y as f32,
            layout.width as f32,
            layout.height as f32,
        );
        // Semantics collection (Phase 07G): nodes are
        // recorded in paint order with logical bounds;
        // keyless ids derive from role+label+ordinal so
        // the same tree shape yields stable ids.
        if let Some(desc) = &layout.view.semantics {
            let ordinal = self
                .semantics
                .iter()
                .filter(|node| node.role == desc.role && node.label == desc.label)
                .count();
            let id = crate::widgets::semantics_id(
                desc.widget_key.as_ref(),
                desc.role,
                desc.label.as_deref(),
                ordinal,
            );
            self.semantics.push(crate::widgets::SemanticsNode {
                id,
                role: desc.role,
                label: desc.label.clone(),
                description: desc.description.clone(),
                value: desc.value.clone(),
                bounds: (node_rect.x, node_rect.y, node_rect.width, node_rect.height),
                button_id: layout.view.button,
                widget_key: desc.widget_key.clone(),
                enabled: desc.enabled,
                checked: desc.checked,
                selected: desc.selected,
                expanded: desc.expanded,
                actions: desc.actions,
            });
        }
        if let Some(sigma) = layout
            .view
            .backdrop_blur
            .filter(|s| *s > 0.0 && s.is_finite())
        {
            self.list.push(DrawCommand::DrawBackdropBlur {
                rect: node_rect,
                sigma,
                opacity: 255,
            });
        }
        if let Some(options) = layer_options {
            self.list.push(DrawCommand::BeginLayer {
                options,
                bounds: Some(node_rect),
            });
        }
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
            let rect = RoundedRect {
                x,
                y,
                width: layout.width,
                height: layout.height,
                radius,
            };
            if depth > 0 {
                self.list.push(DrawCommand::DrawShadow { rect, depth });
            }
            let bottom = tint(layout.view.gradient_end.unwrap_or(top));
            let top = tint(top);
            // The fill used to paint with clip = node bounds
            // (not the inherited one): at fractional density that
            // clip is what guarantees shared edges with no gaps.
            // The shadow, instead, used the inherited clip
            // (emitted above, outside this Push/Pop).
            self.list.push(DrawCommand::PushClip(bounds));
            if let Some(outline) = layout.view.outline {
                // Border = full fill + inset interior, as the
                // former two-step paint_surface did.
                self.list.push(DrawCommand::FillRoundedRect {
                    rect,
                    top: outline,
                    bottom: outline,
                });
                if layout.width > 2 && layout.height > 2 {
                    self.list.push(DrawCommand::FillRoundedRect {
                        rect: rect.inset(),
                        top,
                        bottom,
                    });
                }
            } else {
                self.list
                    .push(DrawCommand::FillRoundedRect { rect, top, bottom });
            }
            self.list.push(DrawCommand::PopClip);
        }
        if let Some(id) = layout.view.button {
            self.hit_areas.push(HitArea { id, clip: bounds });
        }
        let content_x = x + layout.view.padding as i128;
        let content_y = y + layout.view.padding as i128;
        match &layout.view.content {
            Content::Image(image, _, _, opacity) => {
                let inset = layout.view.padding.saturating_mul(2);
                // The image also painted with clip = bounds.
                self.list.push(DrawCommand::PushClip(bounds));
                self.list.push(DrawCommand::DrawImage {
                    image: *image,
                    rect: RoundedRect {
                        x: content_x,
                        y: content_y,
                        width: layout.width.saturating_sub(inset),
                        height: layout.height.saturating_sub(inset),
                        radius: layout.view.radius,
                    },
                    opacity: *opacity,
                });
                self.list.push(DrawCommand::PopClip);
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
                self.list.push(DrawCommand::DrawText {
                    x: content_x,
                    y: content_y,
                    value: value.clone(),
                    color: *color,
                    family: family.clone(),
                    style: *style,
                    wrap: *wrap,
                    align: *align,
                    max_width: Some(inner_width as f32),
                });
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
                        self.list.push(DrawCommand::PushClip(content_clip));
                        self.paint(child, child_x, content_y - offset as i128, content_clip);
                        self.list.push(DrawCommand::PopClip);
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
                let text_w = layout.text_positions.last().map(|&(_, x)| x).unwrap_or(0.0);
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
                // All field content goes under its bounds: the
                // clip the former walk passed to selection,
                // typography and cursor alike.
                self.list.push(DrawCommand::PushClip(bounds));
                // Fondo de selección (antes del texto).
                if selection.1 > selection.0 {
                    let x0 = content_x + pos_of(selection.0) as i128 - eff_i;
                    let x1 = content_x + pos_of(selection.1) as i128 - eff_i;
                    if x1 > x0 {
                        self.list.push(DrawCommand::FillRoundedRect {
                            rect: RoundedRect {
                                x: x0,
                                y: content_y,
                                width: (x1 - x0) as usize,
                                height: inner_h,
                                radius: 0,
                            },
                            top: *selection_color,
                            bottom: *selection_color,
                        });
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
                self.list.push(DrawCommand::DrawText {
                    x: content_x - eff_i,
                    y: content_y,
                    value: shown.to_string(),
                    color: if text.is_empty() {
                        *placeholder_color
                    } else {
                        *color
                    },
                    family: family.clone(),
                    style: *style,
                    wrap: crate::typography::TextWrap::None,
                    align: crate::typography::TextAlign::Start,
                    max_width: None,
                });
                // Cursor (sobre texto y selección).
                if let Some(cursor_offset) = cursor {
                    let cx = content_x + pos_of(*cursor_offset) as i128 - eff_i;
                    self.list.push(DrawCommand::FillRoundedRect {
                        rect: RoundedRect {
                            x: cx,
                            y: content_y,
                            width: 1,
                            height: inner_h,
                            radius: 0,
                        },
                        top: *cursor_color,
                        bottom: *cursor_color,
                    });
                }
                self.list.push(DrawCommand::PopClip);
            }
            Content::Custom(paint) => {
                // Custom vector content paints under its bounds,
                // in local coordinates from the content origin.
                self.list.push(DrawCommand::PushClip(bounds));
                {
                    let mut canvas =
                        Canvas::with_origin(self.list, content_x as f32, content_y as f32);
                    paint.paint(&mut canvas);
                }
                self.list.push(DrawCommand::PopClip);
            }
            Content::Box { .. } | Content::Reveal(..) => {
                let (dx, dy, child) = &layout.children[0];
                self.list.push(DrawCommand::PushClip(bounds));
                self.paint(
                    child,
                    content_x + *dx as i128,
                    content_y + *dy as i128,
                    bounds,
                );
                self.list.push(DrawCommand::PopClip);
            }
            Content::Stack(..) => {
                for (dx, dy, child) in &layout.children {
                    self.paint(
                        child,
                        content_x + *dx as i128,
                        content_y + *dy as i128,
                        clip,
                    );
                }
            }
        }
        if layer_options.is_some() {
            self.list.push(DrawCommand::EndLayer);
        }
    }
}
