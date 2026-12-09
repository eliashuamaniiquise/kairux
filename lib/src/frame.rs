use std::{
    collections::HashMap,
    io::{self, Write},
};

use crate::{Axis, ButtonId, Color, Content, Flow, ScrollId, View, font};

#[derive(Clone, Copy)]
struct Clip {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl Clip {
    fn scaled(self, scale: usize) -> Self {
        Self {
            left: self.left * scale,
            top: self.top * scale,
            right: self.right * scale,
            bottom: self.bottom * scale,
        }
    }

    fn contains(self, x: usize, y: usize) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    fn intersect(self, x: i128, y: i128, width: usize, height: usize) -> Option<Self> {
        let left = x.max(self.left as i128);
        let top = y.max(self.top as i128);
        let right = (x + width as i128).min(self.right as i128);
        let bottom = (y + height as i128).min(self.bottom as i128);
        (left < right && top < bottom).then_some(Self {
            left: left as usize,
            top: top as usize,
            right: right as usize,
            bottom: bottom as usize,
        })
    }
}

#[derive(Clone, Copy)]
struct RoundedRect {
    x: i128,
    y: i128,
    width: usize,
    height: usize,
    radius: usize,
}

impl RoundedRect {
    fn inset(self) -> Self {
        Self {
            x: self.x + 1,
            y: self.y + 1,
            width: self.width - 2,
            height: self.height - 2,
            radius: self.radius.saturating_sub(1),
        }
    }
}

struct HitArea {
    id: ButtonId,
    clip: Clip,
}

struct ScrollArea {
    id: ScrollId,
    clip: Clip,
    max_offset: usize,
}

struct Layout<'a> {
    view: &'a View,
    axis: Option<Axis>,
    width: usize,
    height: usize,
    children: Vec<(usize, usize, Layout<'a>)>,
}

impl<'a> Layout<'a> {
    fn measure(view: &'a View, available_width: usize) -> Self {
        let inset = view.padding.saturating_mul(2);
        let mut axis = None;
        let mut children = Vec::new();
        let (width, height) = match &view.content {
            Content::Text { value, scale, .. } => {
                let mut width = 0;
                let mut height: usize = 0;
                for line in value.split('\n') {
                    let count = line.chars().count();
                    width = width.max(count.saturating_mul(font::ADVANCE).saturating_sub(1));
                    height = height.saturating_add(font::HEIGHT + 1);
                }
                (
                    width.saturating_mul(*scale),
                    (height - 1).saturating_mul(*scale),
                )
            }
            Content::Typography {
                value,
                style,
                family,
                ..
            } => {
                let face = family.face(*style, 1);
                let mut width = 0;
                let mut height: usize = 0;
                for line in value.split('\n') {
                    let line_width = face.line_width(line);
                    width = width.max(line_width);
                    height = height.saturating_add(face.line_height());
                }
                (width, height)
            }
            Content::Box {
                child,
                width,
                height,
                ..
            } => {
                let available = available_width.saturating_sub(inset);
                let child = Self::measure(child, width.unwrap_or(available).min(available));
                let size = (width.unwrap_or(child.width), height.unwrap_or(child.height));
                children.push((0, 0, child));
                size
            }
            Content::Reveal(progress, child) => {
                let child = Self::measure(child, available_width.saturating_sub(inset));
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
                let child = Self::measure(child, width);
                let width = child.width;
                children.push((0, 0, child));
                (width, 0)
            }
            Content::Stack(flow, views) => {
                let inner_width = available_width.saturating_sub(inset);
                children.extend(
                    views
                        .iter()
                        .map(|child| (0, 0, Self::measure(child, inner_width))),
                );
                let gaps = view.gap.saturating_mul(views.len().saturating_sub(1));
                let direction = match flow {
                    Flow::Fixed(direction) => *direction,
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
                axis = Some(direction);
                let mut along = gaps;
                let mut across = 0;
                for (_, _, child) in &children {
                    let (advance, breadth) = direction.orient(child.width, child.height);
                    along = along.saturating_add(advance);
                    across = across.max(breadth);
                }
                direction.orient(along, across)
            }
        };
        Self {
            view,
            axis,
            width: width.saturating_add(inset),
            height: height.saturating_add(inset),
            children,
        }
    }

    fn arrange_root(&mut self, width: usize, height: usize) {
        if matches!(
            self.view.content,
            Content::Scroll(..) | Content::Box { center: true, .. }
        ) {
            self.arrange(width, height);
        } else if let Some(axis) = self.axis {
            let (main, cross) = axis.orient(width, height);
            let (natural_main, natural_cross) = axis.orient(self.width, self.height);
            let main = if self
                .children
                .iter()
                .any(|(_, _, child)| child.view.flex != 0)
            {
                natural_main.max(main)
            } else {
                natural_main
            };
            let cross = if self.view.stretch {
                natural_cross.max(cross)
            } else {
                natural_cross
            };
            let (width, height) = axis.orient(main, cross);
            self.arrange(width, height);
        }
    }

    fn arrange(&mut self, width: usize, height: usize) {
        let previous = (self.width, self.height);
        self.width = width;
        self.height = height;

        if let Content::Box { center, .. } = self.view.content {
            let (x, y, child) = &mut self.children[0];
            let inset = self.view.padding.saturating_mul(2);
            let inner = (width.saturating_sub(inset), height.saturating_sub(inset));
            if center {
                *x = inner.0.saturating_sub(child.width) / 2;
                *y = inner.1.saturating_sub(child.height) / 2;
                child.arrange(child.width, child.height);
            } else {
                child.arrange_root(inner.0, inner.1);
            }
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
            child.arrange_root(content_width, height.saturating_sub(inset));
            if self.view.content_max_width.is_some() {
                *offset_x = inner_width.saturating_sub(child.width.min(content_width)) / 2;
            }
            return;
        }
        let Some(axis) = self.axis else {
            return;
        };
        let (main, cross) = axis.orient(width, height);
        let mut extra = main.saturating_sub(axis.orient(previous.0, previous.1).0);
        let inner_cross = cross.saturating_sub(self.view.padding.saturating_mul(2));
        let mut weight_left: u128 = self
            .children
            .iter()
            .map(|(_, _, child)| u128::from(child.view.flex))
            .sum();
        let mut offset: usize = 0;
        for (x, y, child) in &mut self.children {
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
            let advance = advance.saturating_add(share);
            let breadth = if self.view.stretch {
                breadth.max(inner_cross)
            } else {
                breadth
            };
            (*x, *y) = axis.orient(offset, 0);
            let (width, height) = axis.orient(advance, breadth);
            child.arrange(width, height);
            offset = offset.saturating_add(advance).saturating_add(self.view.gap);
        }
    }

    fn paint(&self, frame: &mut Frame, x: i128, y: i128, clip: Clip) {
        let Some(bounds) = clip.intersect(x, y, self.width, self.height) else {
            return;
        };
        if let Some(top) = self.view.background {
            let pressed = self.view.button.is_some() && self.view.button == frame.pressed;
            let overlay = self.view.pressed_overlay.filter(|_| pressed);
            let tint = |color: Color| {
                overlay.map_or(color, |(overlay, coverage)| color.mix(overlay, coverage))
            };
            let radius = self.view.radius.min(self.width / 2).min(self.height / 2);
            let depth = if pressed {
                self.view.elevation / 2
            } else {
                self.view.elevation
            };
            if depth > 0 {
                frame.shadow(clip, (x, y), (self.width, self.height), radius, depth);
            }

            let bottom = tint(self.view.gradient_end.unwrap_or(top));
            let top = tint(top);
            let surface = RoundedRect {
                x,
                y,
                width: self.width,
                height: self.height,
                radius,
            };
            if let Some(outline) = self.view.outline {
                frame.paint_surface(bounds, surface, (outline, outline));
                if self.width > 2 && self.height > 2 {
                    let inner = surface.inset();
                    if let Some(inside) =
                        bounds.intersect(inner.x, inner.y, inner.width, inner.height)
                    {
                        frame.paint_surface(inside, inner, (top, bottom));
                    }
                }
            } else {
                frame.paint_surface(bounds, surface, (top, bottom));
            }
        }
        if let Some(id) = self.view.button {
            frame.hit_areas.push(HitArea { id, clip: bounds });
        }
        let content_x = x + self.view.padding as i128;
        let content_y = y + self.view.padding as i128;
        match &self.view.content {
            Content::Text {
                value,
                color,
                scale,
            } => {
                frame.draw_text(content_x, content_y, value, *color, *scale, clip);
            }
            Content::Typography {
                value,
                color,
                style,
                family,
            } => {
                frame.draw_typography(
                    content_x,
                    content_y,
                    value,
                    *color,
                    family.face(*style, frame.density),
                    clip,
                );
            }
            Content::Scroll(id, _) => {
                let inset = self.view.padding.saturating_mul(2);
                let width = self.width.saturating_sub(inset);
                let height = self.height.saturating_sub(inset);
                if let Some(viewport) = bounds.intersect(content_x, content_y, width, height) {
                    let (offset_x, _, child) = &self.children[0];
                    let max_offset = child.height.saturating_sub(height);
                    let offset = frame
                        .scroll_offsets
                        .get(id)
                        .copied()
                        .unwrap_or(0)
                        .min(max_offset);
                    if offset == 0 {
                        frame.scroll_offsets.remove(id);
                    } else {
                        frame.scroll_offsets.insert(*id, offset);
                    }
                    frame.scroll_areas.push(ScrollArea {
                        id: *id,
                        clip: viewport,
                        max_offset,
                    });
                    let child_x = content_x + *offset_x as i128;
                    let visible_width = width.min(self.view.content_max_width.unwrap_or(width));
                    if let Some(content_clip) =
                        viewport.intersect(child_x, content_y, visible_width, height)
                    {
                        child.paint(frame, child_x, content_y - offset as i128, content_clip);
                    }
                }
            }
            Content::Box { .. } | Content::Reveal(..) => {
                let (dx, dy, child) = &self.children[0];
                child.paint(
                    frame,
                    content_x + *dx as i128,
                    content_y + *dy as i128,
                    bounds,
                );
            }
            Content::Stack(..) => {
                for (dx, dy, child) in &self.children {
                    child.paint(
                        frame,
                        content_x + *dx as i128,
                        content_y + *dy as i128,
                        clip,
                    );
                }
            }
        }
    }
}

/// Superficie RGB de 8 bits por canal, en orden de filas.
pub struct Frame {
    width: usize,
    height: usize,
    density: usize,
    pixels: Vec<Color>,
    background: Color,
    hit_areas: Vec<HitArea>,
    scroll_areas: Vec<ScrollArea>,
    scroll_offsets: HashMap<ScrollId, usize>,
    pressed: Option<ButtonId>,
}

impl Frame {
    pub fn new(width: usize, height: usize, background: Color) -> io::Result<Self> {
        let count = Self::pixel_count(width, height)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).map_err(io::Error::other)?;
        pixels.resize(count, background);
        Ok(Self {
            width,
            height,
            density: 1,
            pixels,
            background,
            hit_areas: Vec::new(),
            scroll_areas: Vec::new(),
            scroll_offsets: HashMap::new(),
            pressed: None,
        })
    }

    fn pixel_count(width: usize, height: usize) -> io::Result<usize> {
        if width == 0 || height == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "superficie vacía",
            ));
        }
        width.checked_mul(height).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "superficie demasiado grande")
        })
    }

    /// Cambia el tamaño de la superficie. Renderiza de nuevo antes de leerla.
    pub fn resize(&mut self, width: usize, height: usize) -> io::Result<()> {
        self.resize_with_density(width, height, self.density)
    }

    /// Ajusta las dimensiones lógicas y rasteriza cada unidad en 1× o 2×.
    pub fn resize_with_density(
        &mut self,
        width: usize,
        height: usize,
        density: usize,
    ) -> io::Result<()> {
        if !matches!(density, 1 | 2) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "densidad inválida",
            ));
        }
        if (width, height, density) == (self.width, self.height, self.density) {
            return Ok(());
        }
        let count = Self::pixel_count(width, height)?
            .checked_mul(density * density)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "superficie demasiado grande")
            })?;
        self.pixels
            .try_reserve(count.saturating_sub(self.pixels.len()))
            .map_err(io::Error::other)?;
        self.pixels.resize(count, self.background);
        self.pixels.fill(self.background);
        self.width = width;
        self.height = height;
        self.density = density;
        self.hit_areas.clear();
        self.scroll_areas.clear();
        self.pressed = None;
        Ok(())
    }

    /// Tamaño intrínseco del árbol en su disposición compacta, en píxeles lógicos.
    pub fn intrinsic_size(root: &View) -> (usize, usize) {
        let layout = Layout::measure(root, 0);
        (layout.width, layout.height)
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// Dimensiones físicas del búfer devuelto por `pixels`.
    pub fn pixel_dimensions(&self) -> (usize, usize) {
        (self.width * self.density, self.height * self.density)
    }

    pub fn pixels(&self) -> &[Color] {
        &self.pixels
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn background(&self) -> Color {
        self.background
    }

    pub fn render(&mut self, root: &View) {
        self.pixels.fill(self.background);
        self.hit_areas.clear();
        self.scroll_areas.clear();
        let mut layout = Layout::measure(root, self.width);
        layout.arrange_root(self.width, self.height);
        let clip = Clip {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        };
        layout.paint(self, 0, 0, clip);
    }

    fn button_at(&self, x: usize, y: usize) -> Option<ButtonId> {
        self.hit_areas
            .iter()
            .rev()
            .find(|area| area.clip.contains(x, y))
            .map(|area| area.id)
    }

    /// Registra la pulsación del botón primario en coordenadas del búfer.
    pub fn pointer_down(&mut self, x: usize, y: usize) -> bool {
        let pressed = self.button_at(x, y);
        std::mem::replace(&mut self.pressed, pressed) != pressed
    }

    pub fn pressed_button(&self) -> Option<ButtonId> {
        self.pressed
    }

    /// Cancela una pulsación al iniciar un gesto o perder el puntero.
    pub fn pointer_cancel(&mut self) -> bool {
        self.pressed.take().is_some()
    }

    /// Activa el botón si la pulsación y la liberación ocurren sobre el mismo control.
    pub fn pointer_up(&mut self, x: usize, y: usize) -> Option<ButtonId> {
        let pressed = self.pressed.take();
        pressed.filter(|&id| Some(id) == self.button_at(x, y))
    }

    /// Desplaza el contenedor visible bajo el puntero. Un delta positivo baja.
    /// Si devuelve `true`, renderiza de nuevo antes de procesar otro evento.
    pub fn scroll_vertical(&mut self, x: usize, y: usize, delta: isize) -> bool {
        for area in self
            .scroll_areas
            .iter()
            .rev()
            .filter(|area| area.clip.contains(x, y))
        {
            let offset = self.scroll_offsets.get(&area.id).copied().unwrap_or(0);
            let next = offset.saturating_add_signed(delta).min(area.max_offset);
            if next != offset {
                self.scroll_offsets.insert(area.id, next);
                self.hit_areas.clear();
                self.pressed = None;
                return true;
            }
        }
        false
    }

    fn fill_pixels(&mut self, clip: Clip, color: Color) {
        for row in clip.top..clip.bottom {
            let offset = row * self.pixel_dimensions().0;
            self.pixels[offset + clip.left..offset + clip.right].fill(color);
        }
    }

    fn blend(&mut self, x: usize, y: usize, color: Color, coverage: u8) {
        let width = self.pixel_dimensions().0;
        let target = &mut self.pixels[y * width + x];
        *target = target.mix(color, coverage);
    }

    fn shadow(
        &mut self,
        clip: Clip,
        (x, y): (i128, i128),
        (width, height): (usize, usize),
        radius: usize,
        depth: u8,
    ) {
        let clip = clip.scaled(self.density);
        let x = x * self.density as i128;
        let y = y * self.density as i128;
        let width = width.saturating_mul(self.density);
        let height = height.saturating_mul(self.density);
        let radius = radius.saturating_mul(self.density);
        let offset = usize::from(depth) * self.density;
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
                    self.blend(column, row, Color(0, 15, 11), coverage);
                }
            }
        }
    }

    fn paint_surface(
        &mut self,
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
        let clip = clip.scaled(self.density);
        let x = x * self.density as i128;
        let y = y * self.density as i128;
        let width = width.saturating_mul(self.density);
        let height = height.saturating_mul(self.density);
        let radius = radius.saturating_mul(self.density);
        if radius == 0 && top == bottom {
            self.fill_pixels(clip, top);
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
                        self.blend(column, row, color, coverage);
                    }
                }
                if let Some(span) =
                    clip.intersect(left + 1, row as i128, (right - left - 1).max(0) as usize, 1)
                {
                    self.fill_pixels(span, color);
                }
            } else if let Some(span) =
                clip.intersect(left, row as i128, (right - left + 1) as usize, 1)
            {
                self.fill_pixels(span, color);
            }
        }
    }

    fn draw_typography(
        &mut self,
        x: i128,
        y: i128,
        value: &str,
        color: Color,
        face: crate::typeface::Typeface,
        clip: Clip,
    ) {
        let clip = clip.scaled(self.density);
        let x = x * self.density as i128;
        let y = y * self.density as i128;
        let height = face.line_height() * self.density;
        for (line, value) in value.split('\n').enumerate() {
            let line_top = y + line as i128 * height as i128;
            if line_top >= clip.bottom as i128 {
                break;
            }
            if line_top + height as i128 <= clip.top as i128 {
                continue;
            }
            for (advance, glyph) in face.layout(value, self.density) {
                let left = x + advance + i128::from(glyph.left);
                let top = line_top + i128::from(glyph.top);
                if let Some(area) = clip.intersect(left, top, glyph.width, glyph.height) {
                    for row in area.top..area.bottom {
                        let offset = (row as i128 - top) as usize * glyph.width;
                        for column in area.left..area.right {
                            let coverage =
                                glyph.coverage[offset + (column as i128 - left) as usize];
                            if coverage > 0 {
                                self.blend(column, row, color, coverage);
                            }
                        }
                    }
                }
            }
        }
    }

    fn draw_text(&mut self, x: i128, y: i128, value: &str, color: Color, scale: usize, clip: Clip) {
        let line_height = (font::HEIGHT + 1).saturating_mul(scale) as i128;
        let advance = font::ADVANCE.saturating_mul(scale) as i128;
        let first_line =
            ((clip.top as i128 - y).max(0) / line_height).min(usize::MAX as i128) as usize;
        let first_char =
            ((clip.left as i128 - x).max(0) / advance).min(usize::MAX as i128) as usize;
        for (line, value) in value.split('\n').enumerate().skip(first_line) {
            let top = y + line as i128 * line_height;
            if top >= clip.bottom as i128 {
                break;
            }
            for (index, character) in value.chars().enumerate().skip(first_char) {
                let left = x + index as i128 * advance;
                if left >= clip.right as i128 {
                    break;
                }
                for (dy, bits) in font::glyph(character).into_iter().enumerate() {
                    for dx in 0..5 {
                        if bits & (16 >> dx) != 0 {
                            let x = left + dx as i128 * scale as i128;
                            let y = top + dy as i128 * scale as i128;
                            if let Some(pixel) = clip.intersect(x, y, scale, scale) {
                                self.fill_pixels(pixel.scaled(self.density), color);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn write_ppm(&self, mut output: impl Write) -> io::Result<()> {
        let (width, height) = self.pixel_dimensions();
        write!(output, "P6\n{width} {height}\n255\n")?;
        for &Color(red, green, blue) in &self.pixels {
            output.write_all(&[red, green, blue])?;
        }
        output.flush()
    }

    /// Presenta dos filas de píxeles por línea en una terminal ANSI truecolor.
    pub fn write_terminal(&self, mut output: impl Write) -> io::Result<()> {
        let (width, height) = self.pixel_dimensions();
        for y in (0..height).step_by(2) {
            let mut previous = None;
            for x in 0..width {
                let Color(r, g, b) = self.pixels[y * width + x];
                let Color(br, bg, bb) = if y + 1 < height {
                    self.pixels[(y + 1) * width + x]
                } else {
                    self.background
                };
                let colors = (r, g, b, br, bg, bb);
                if previous != Some(colors) {
                    write!(output, "\x1b[38;2;{r};{g};{b};48;2;{br};{bg};{bb}m")?;
                    previous = Some(colors);
                }
                write!(output, "▀")?;
            }
            writeln!(output, "\x1b[0m")?;
        }
        output.flush()
    }
}
