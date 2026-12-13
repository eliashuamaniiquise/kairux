//! Medición y disposición de vistas posicionadas.
//!
//! Layout no dibuja píxeles, no modifica la superficie ni
//! registra eventos. La representación conserva referencia a
//! la vista y a los hijos ya posicionados: el recorrido de
//! composición (`compositor`) consume esa estructura sin
//! recalcular dimensiones.

use std::collections::HashMap;

use crate::typography::{FontManager, FontManagerError, LayoutConfig, TextWrap};

use super::layout_cache::{CachedLayout, LayoutCache};
use crate::{
    Axis, ButtonId, Content, CrossAxisAlignment, Flow, HorizontalAlignment, MainAxisAlignment,
    ScrollId, VerticalAlignment, View,
};

pub(super) struct Layout<'a> {
    pub(super) view: &'a View,
    pub(super) axis: Option<Axis>,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) children: Vec<(usize, usize, Layout<'a>)>,
    /// Posiciones de inserción `(byte_offset, x)` de un campo
    /// de texto (vacío en el resto de vistas).
    pub(super) text_positions: Vec<(usize, f32)>,
}

impl<'a> Layout<'a> {
    /// Devuelve los límites verticales del campo en coordenadas locales.
    /// Cada scroll ancestro lo acerca a su área visible antes de pintar.
    pub(super) fn reveal_text_field(
        &self,
        target: ButtonId,
        offsets: &mut HashMap<ScrollId, usize>,
    ) -> Option<(usize, usize)> {
        if self.view.button == Some(target)
            && matches!(self.view.content, Content::TextField { .. })
        {
            return Some((0, self.height));
        }

        let (y, child, (mut top, mut bottom)) =
            self.children.iter().find_map(|(_, y, child)| {
                child
                    .reveal_text_field(target, offsets)
                    .map(|bounds| (*y, child, bounds))
            })?;
        if let Content::Scroll(id, _) = self.view.content {
            let height = self
                .height
                .saturating_sub(self.view.padding.saturating_mul(2));
            if height == 0 {
                return None;
            }
            let max_offset = child.height.saturating_sub(height);
            let offset = offsets.get(&id).copied().unwrap_or(0).min(max_offset);
            let next = offset
                .max(bottom.saturating_sub(height))
                .min(top)
                .min(max_offset);
            offsets.insert(id, next);
            top = top.saturating_sub(next).min(height);
            bottom = bottom.saturating_sub(next).min(height);
        }
        let origin = self.view.padding.saturating_add(y);
        Some((origin.saturating_add(top), origin.saturating_add(bottom)))
    }

    pub(super) fn measure(
        view: &'a View,
        available_width: usize,
        fonts: &FontManager,
        density: f32,
    ) -> Result<Self, FontManagerError> {
        Self::measure_entry(view, available_width, fonts, density, &mut None)
    }

    /// Measure with the incremental layout cache (06B):
    /// hits restore the cached skeleton bound to the new
    /// tree; misses measure (recursively, also cached)
    /// and store. Subtrees containing Custom paint are
    /// never stored (their measure cannot be hashed).
    pub(super) fn measure_with_cache(
        view: &'a View,
        available_width: usize,
        fonts: &FontManager,
        density: f32,
        cache: &mut LayoutCache,
    ) -> Result<Self, FontManagerError> {
        Self::measure_entry(view, available_width, fonts, density, &mut Some(cache))
    }

    fn measure_entry(
        view: &'a View,
        available_width: usize,
        fonts: &FontManager,
        density: f32,
        cache: &mut Option<&mut LayoutCache>,
    ) -> Result<Self, FontManagerError> {
        let density = if density.is_finite() && density > 0.0 {
            density
        } else {
            1.0
        };
        if let Some(cache) = cache.as_deref_mut() {
            let (hash, has_custom) = view.layout_hash();
            let key = (hash, available_width, fonts.generation(), density.to_bits());
            if !has_custom && let Some(cached) = cache.get(key) {
                return Ok(cached.restore(view));
            }
            let layout = Self::measure_inner(
                view,
                available_width,
                fonts,
                density,
                &mut Some(&mut *cache),
            )?;
            if !has_custom {
                cache.insert(key, CachedLayout::capture(&layout));
            }
            return Ok(layout);
        }
        Self::measure_inner(view, available_width, fonts, density, cache)
    }

    fn measure_inner(
        view: &'a View,
        available_width: usize,
        fonts: &FontManager,
        density: f32,
        cache: &mut Option<&mut LayoutCache>,
    ) -> Result<Self, FontManagerError> {
        let inset = view.padding.saturating_mul(2);
        let mut axis = None;
        let mut children = Vec::new();
        let mut text_positions: Vec<(usize, f32)> = Vec::new();
        let (width, height) = match &view.content {
            Content::Image(_, width, height, _) => (
                if available_width == 0 {
                    *width
                } else {
                    (*width).min(available_width.saturating_sub(inset))
                },
                *height,
            ),
            Content::Custom(paint) => {
                // Custom content reserves the box its measure()
                // reports, capped by available width like Image.
                let (width, height) = paint.measure();
                (
                    if available_width == 0 {
                        width
                    } else {
                        width.min(available_width.saturating_sub(inset))
                    },
                    height,
                )
            }
            Content::TextField {
                text,
                placeholder,
                style,
                family,
                ..
            } => {
                let shown: &str = if text.is_empty() {
                    placeholder.as_deref().unwrap_or("")
                } else {
                    text
                };
                let config = LayoutConfig::new().density(density).wrap(TextWrap::None);
                let managed = fonts.layout(family, shown, style, &config)?;
                if let Some(line) = managed.layout.lines.first() {
                    text_positions = line
                        .glyphs
                        .iter()
                        .map(|glyph| (glyph.byte_index, glyph.x / density))
                        .collect();
                    let end_byte = line
                        .glyphs
                        .last()
                        .map(|glyph| glyph.byte_index + glyph.character.len_utf8())
                        .unwrap_or(0);
                    text_positions.push((end_byte, line.width / density));
                } else {
                    text_positions.push((0, 0.0));
                }
                // Single-line fields scroll internally
                // (scroll_x), so their measured width
                // clamps to the available width instead of
                // reporting the full text width and
                // widening ancestor columns past the
                // viewport (Phase 07G gallery audit).
                // Available 0 (intrinsic probes) keeps the
                // natural width.
                let natural = managed.layout.logical_width().ceil().max(0.0) as usize;
                let width = if available_width > inset {
                    natural.min(available_width - inset)
                } else {
                    natural
                };
                (
                    width,
                    managed.layout.logical_height().ceil().max(0.0) as usize,
                )
            }
            Content::Typography {
                value,
                style,
                family,
                wrap,
                align,
                ..
            } => {
                // Same composition as painting, at the
                // frame density (Phase 07G width audit):
                // measuring at density 1 while painting at
                // presentation density lets hinted advances
                // diverge a few percent, so wrapped lines
                // painted wider than they measured and
                // clipped at the screen edge on devices.
                // Sizes are converted back to logical px.
                let inner = available_width.saturating_sub(inset);
                let mut config = LayoutConfig::new()
                    .density(density)
                    .wrap(*wrap)
                    .align(*align);
                if *wrap != TextWrap::None && inner > 0 {
                    config = config.max_width(inner as f32);
                }
                let managed = fonts.layout(family, value, style, &config)?;
                (
                    managed.layout.logical_width().ceil().max(0.0) as usize,
                    managed.layout.logical_height().ceil().max(0.0) as usize,
                )
            }
            Content::Box {
                child,
                width,
                height,
                min_width,
                max_width,
                min_height,
                max_height,
                ..
            } => {
                // Restricciones en saturación, sin infinitos
                // aritméticos: cada límite explícito recorta el
                // disponible del hijo y el tamaño resultante.
                let available = available_width.saturating_sub(inset);
                let mut child_avail = available;
                if let Some(w) = width {
                    child_avail = child_avail.min(*w);
                }
                if let Some(m) = max_width {
                    child_avail = child_avail.min(*m);
                }
                if let Some(m) = min_width {
                    child_avail = child_avail.max(*m);
                }
                let child = Self::measure_entry(child, child_avail, fonts, density, cache)?;
                let mut size_w = width.unwrap_or(child.width);
                if let Some(m) = max_width {
                    size_w = size_w.min(*m);
                }
                if let Some(m) = min_width {
                    size_w = size_w.max(*m);
                }
                let mut size_h = height.unwrap_or(child.height);
                if let Some(m) = max_height {
                    size_h = size_h.min(*m);
                }
                if let Some(m) = min_height {
                    size_h = size_h.max(*m);
                }
                children.push((0, 0, child));
                (size_w, size_h)
            }
            Content::Reveal(progress, child) => {
                let child = Self::measure_entry(
                    child,
                    available_width.saturating_sub(inset),
                    fonts,
                    density,
                    cache,
                )?;
                let max = u128::from(u16::MAX);
                let height =
                    ((child.height as u128 * u128::from(*progress) + max / 2) / max) as usize;
                let width = child.width;
                children.push((0, 0, child));
                (width, height)
            }
            Content::Scroll(_, child) => {
                let inner_width = available_width.saturating_sub(inset);
                let width = inner_width.min(view.content_max_width.unwrap_or(usize::MAX));
                let child = Self::measure_entry(child, width, fonts, density, cache)?;
                let width = child.width;
                children.push((0, 0, child));
                (width, 0)
            }
            Content::Stack(flow, views) => {
                let inner_width = available_width.saturating_sub(inset);
                for child in views {
                    children.push((
                        0,
                        0,
                        Self::measure_entry(child, inner_width, fonts, density, cache)?,
                    ));
                }
                let gaps = view.gap.saturating_mul(views.len().saturating_sub(1));
                let direction = match flow {
                    Flow::Fixed(direction) => *direction,
                    Flow::Overlay => Axis::Vertical,
                    Flow::RowOrColumn => {
                        let row_width = children.iter().fold(gaps, |width, (_, _, child)| {
                            width.saturating_add(child.width)
                        });
                        if row_width <= inner_width {
                            Axis::Horizontal
                        } else {
                            Axis::Vertical
                        }
                    }
                };
                if matches!(flow, Flow::Overlay) {
                    // Overlapping stack: the node takes the
                    // base child's size; overlays are
                    // arranged over the full rect in arrange().
                    children
                        .first()
                        .map(|(_, _, child)| (child.width, child.height))
                        .unwrap_or((0, 0))
                } else {
                    axis = Some(direction);
                    // Flex children in a row must be measured
                    // with the width that actually remains after
                    // their fixed siblings and the gaps, not the
                    // full inner width. Otherwise wrappable text
                    // inside a flex column wraps at the full row
                    // width and overflows by the fixed siblings'
                    // size (Phase 07B, MessageItem regression).
                    if matches!(direction, Axis::Horizontal) {
                        let total_weight: u32 =
                            children.iter().map(|(_, _, child)| child.view.flex).sum();
                        if total_weight > 0 {
                            let fixed: usize = children
                                .iter()
                                .filter(|(_, _, child)| child.view.flex == 0)
                                .map(|(_, _, child)| child.width)
                                .sum();
                            let mut pool = inner_width.saturating_sub(fixed.saturating_add(gaps));
                            let mut weight_left = u128::from(total_weight);
                            for index in 0..children.len() {
                                let weight = children[index].2.view.flex;
                                if weight == 0 {
                                    continue;
                                }
                                let share =
                                    (pool as u128 * u128::from(weight) / weight_left) as usize;
                                pool = pool.saturating_sub(share);
                                weight_left -= u128::from(weight);
                                children[index].2 = Self::measure_entry(
                                    &views[index],
                                    share,
                                    fonts,
                                    density,
                                    cache,
                                )?;
                            }
                        }
                    }
                    let mut along = gaps;
                    let mut across = 0;
                    for (_, _, child) in &children {
                        let (advance, breadth) = direction.orient(child.width, child.height);
                        along = along.saturating_add(advance);
                        across = across.max(breadth);
                    }
                    direction.orient(along, across)
                }
            }
        };
        Ok(Self {
            view,
            axis,
            width: width.saturating_add(inset),
            height: height.saturating_add(inset),
            children,
            text_positions,
        })
    }

    pub(super) fn arrange_root(&mut self, width: usize, height: usize) {
        let box_aligned = matches!(
            &self.view.content,
            Content::Box { halign, valign, .. }
                if *halign != HorizontalAlignment::Start
                    || *valign != VerticalAlignment::Start
        );
        let is_overlay = matches!(
            &self.view.content,
            Content::Stack(crate::core::Flow::Overlay, _)
        );
        if matches!(self.view.content, Content::Scroll(..)) || box_aligned || is_overlay {
            self.arrange(width, height);
        } else if matches!(self.view.content, Content::Box { .. }) {
            // Conserva la caja medida, pero dispone al hijo incluso
            // cuando se llega aquí desde un contenedor alineado.
            self.arrange(self.width, self.height);
        } else if let Some(axis) = self.axis {
            let (main, cross) = axis.orient(width, height);
            let (natural_main, natural_cross) = axis.orient(self.width, self.height);
            // Con flex o con alineación no inicial el contenedor
            // adopta el tamaño disponible para poder distribuir;
            // sin ninguna de las dos conserva su tamaño natural.
            let main = if self
                .children
                .iter()
                .any(|(_, _, child)| child.view.flex != 0)
                || self.view.main_alignment != MainAxisAlignment::Start
            {
                natural_main.max(main)
            } else {
                natural_main
            };
            let cross =
                if self.view.stretch || self.view.cross_alignment != CrossAxisAlignment::Start {
                    natural_cross.max(cross)
                } else {
                    natural_cross
                };
            let (width, height) = axis.orient(main, cross);
            self.arrange(width, height);
        }
    }

    pub(super) fn arrange(&mut self, width: usize, height: usize) {
        let previous = (self.width, self.height);
        self.width = width;
        self.height = height;

        if let Content::Box { halign, valign, .. } = self.view.content {
            let (x, y, child) = &mut self.children[0];
            let inset = self.view.padding.saturating_mul(2);
            let inner = (width.saturating_sub(inset), height.saturating_sub(inset));
            *x = match halign {
                HorizontalAlignment::Start => 0,
                HorizontalAlignment::Center => inner.0.saturating_sub(child.width) / 2,
                HorizontalAlignment::End => inner.0.saturating_sub(child.width),
            };
            *y = match valign {
                VerticalAlignment::Start => 0,
                VerticalAlignment::Center => inner.1.saturating_sub(child.height) / 2,
                VerticalAlignment::End => inner.1.saturating_sub(child.height),
            };
            // En un eje alineado el hijo conserva su tamaño
            // natural; en el eje inicial puede expandirse
            // (flex/stretch del hijo, como hasta ahora).
            let arrange_w = if halign == HorizontalAlignment::Start {
                inner.0
            } else {
                child.width
            };
            let arrange_h = if valign == VerticalAlignment::Start {
                inner.1
            } else {
                child.height
            };
            child.arrange_root(arrange_w, arrange_h);
            return;
        }
        if let Content::Reveal(..) = self.view.content {
            let (_, _, child) = &mut self.children[0];
            let inset = self.view.padding.saturating_mul(2);
            child.arrange_root(width.saturating_sub(inset), child.height);
            return;
        }
        if let Content::Scroll(..) = self.view.content {
            let (offset_x, _, child) = &mut self.children[0];
            let inset = self.view.padding.saturating_mul(2);
            let inner_width = width.saturating_sub(inset);
            let content_width = inner_width.min(self.view.content_max_width.unwrap_or(usize::MAX));
            // Arrange at the child's natural height, not
            // the viewport height: aligned boxes take the
            // arranged height verbatim, which would erase
            // the scrollable overflow (max_offset became
            // 0 and centered content could not scroll).
            child.arrange_root(content_width, child.height);
            if self.view.content_max_width.is_some() {
                *offset_x = inner_width.saturating_sub(child.width.min(content_width)) / 2;
            }
            return;
        }
        if matches!(
            &self.view.content,
            Content::Stack(crate::core::Flow::Overlay, _)
        ) {
            // Every layer arranges over the full node rect;
            // overlays position their own content inside.
            for (x, y, child) in &mut self.children {
                *x = 0;
                *y = 0;
                // arrange_root (not arrange) so layers keep
                // their measured size: the base expands like
                // a root, wrappers keep their viewport size.
                child.arrange_root(width, height);
            }
            return;
        }
        let Some(axis) = self.axis else {
            return;
        };
        let (main, cross) = axis.orient(width, height);
        let natural_main = axis.orient(previous.0, previous.1).0;
        let mut extra = main.saturating_sub(natural_main);
        let inner_cross = cross.saturating_sub(self.view.padding.saturating_mul(2));
        let has_flex = self
            .children
            .iter()
            .any(|(_, _, child)| child.view.flex != 0);
        // Primera pasada: avances con flex. La distribución es la
        // histórica y determinista: cada hijo flex recibe
        // `extra_restante * peso / peso_restante` y el residuo
        // de la división entera queda para el último hijo flex,
        // sin huecos ni pérdidas.
        let mut weight_left: u128 = self
            .children
            .iter()
            .map(|(_, _, child)| u128::from(child.view.flex))
            .sum();
        let mut spans: Vec<(usize, usize)> = Vec::with_capacity(self.children.len());
        for (_, _, child) in &self.children {
            let weight = u128::from(child.view.flex);
            let share = if weight == 0 {
                0
            } else {
                let share = (extra as u128 * weight / weight_left) as usize;
                weight_left -= weight;
                extra -= share;
                share
            };
            let (advance, breadth) = axis.orient(child.width, child.height);
            spans.push((advance.saturating_add(share), breadth));
        }
        // Segunda pasada: colocación. Con flex no queda espacio
        // libre que alinear; sin flex, la alineación principal
        // reparte `free` y la transversal posiciona cada hijo.
        let free = if has_flex {
            0
        } else {
            main.saturating_sub(natural_main)
        };
        let count = spans.len();
        let (mut offset, between): (usize, Vec<usize>) = if count == 0 {
            (0, Vec::new())
        } else {
            match self.view.main_alignment {
                MainAxisAlignment::Start => (0, vec![0; count - 1]),
                MainAxisAlignment::Center => (free / 2, vec![0; count - 1]),
                MainAxisAlignment::End => (free, vec![0; count - 1]),
                MainAxisAlignment::SpaceBetween => {
                    if count == 1 {
                        (0, Vec::new())
                    } else {
                        let base = free / (count - 1);
                        let rem = free % (count - 1);
                        (
                            0,
                            (0..count - 1)
                                .map(|i| base + usize::from(i < rem))
                                .collect(),
                        )
                    }
                }
                MainAxisAlignment::SpaceAround => {
                    let unit = free / count;
                    let rem = free % count;
                    (
                        unit / 2,
                        (0..count - 1)
                            .map(|i| unit + usize::from(i < rem))
                            .collect(),
                    )
                }
                MainAxisAlignment::SpaceEvenly => {
                    let slots = count + 1;
                    let base = free / slots;
                    let rem = free % slots;
                    let slot = |i: usize| base + usize::from(i < rem);
                    (slot(0), (1..count).map(slot).collect())
                }
            }
        };
        for (index, ((x, y, child), (advance, breadth))) in
            self.children.iter_mut().zip(spans).enumerate()
        {
            let breadth = if self.view.cross_alignment == CrossAxisAlignment::Stretch {
                breadth.max(inner_cross)
            } else {
                breadth
            };
            let cross_pos = match self.view.cross_alignment {
                CrossAxisAlignment::Start | CrossAxisAlignment::Stretch => 0,
                CrossAxisAlignment::Center => inner_cross.saturating_sub(breadth) / 2,
                CrossAxisAlignment::End => inner_cross.saturating_sub(breadth),
            };
            (*x, *y) = axis.orient(offset, cross_pos);
            let (width, height) = axis.orient(advance, breadth);
            child.arrange(width, height);
            offset = offset.saturating_add(advance);
            if index + 1 < count {
                offset = offset
                    .saturating_add(self.view.gap)
                    .saturating_add(between[index]);
            }
        }
    }
}
