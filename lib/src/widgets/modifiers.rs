//! Modificadores compartidos de los builders declarativos.
//!
//! Responsabilidad concreta: almacenar los modificadores que un
//! builder ha recibido y aplicarlos **una sola vez, en un orden
//! fijo documentado**, sobre el `View` ya construido con las
//! funciones funcionales existentes. No hay una segunda
//! semántica: cada setter aquí termina llamando al modificador
//! homónimo de `View`.
//!
//! Orden fijo de aplicación en `apply`: fondo (sólido o
//! degradado, el último setter gana porque comparten campo) →
//! borde → elevación → capa de pulsación → radio →
//! `content_max_width` → padding → gap → flex → stretch. Los
//! campos de `View` son independientes salvo fondo/degradado,
//! así que el orden solo es observable ahí.

use crate::core::{BlendMode, ColorA, ImageFilter, LayerOptions, Vector};
use crate::{Color, CrossAxisAlignment, MainAxisAlignment, View};

#[derive(Clone, Copy)]
enum Background {
    Solid(Color),
    Gradient(Color, Color),
}

/// Modificadores pendientes de un builder, aún sin aplicar.
#[derive(Default)]
pub(crate) struct ViewModifiers {
    background: Option<Background>,
    outline: Option<Color>,
    elevation: u8,
    pressed_overlay: Option<(Color, u8)>,
    radius: usize,
    content_max_width: Option<usize>,
    padding: Option<usize>,
    gap: Option<usize>,
    flex: Option<u32>,
    main_alignment: Option<MainAxisAlignment>,
    cross_alignment: Option<CrossAxisAlignment>,
    stretch: bool,
    layer_options: Option<LayerOptions>,
    backdrop_blur: Option<f32>,
}

impl ViewModifiers {
    /// Modificadores con un `flex` inicial ya fijado (Spacer/Expanded).
    pub(crate) fn with_flex(weight: u32) -> Self {
        Self {
            flex: Some(weight),
            ..Self::default()
        }
    }

    /// Modificadores con fondo, padding y radio por defecto del
    /// componente (Chip/Badge); los setters del builder los pisan.
    pub(crate) fn with_surface(background: Option<Color>, padding: usize, radius: usize) -> Self {
        Self {
            background: background.map(Background::Solid),
            padding: Some(padding),
            radius,
            ..Self::default()
        }
    }

    pub(crate) fn padding_value(&self) -> usize {
        self.padding.unwrap_or(0)
    }

    pub(crate) fn set_background(&mut self, color: Color) {
        self.background = Some(Background::Solid(color));
    }

    pub(crate) fn set_gradient(&mut self, top: Color, bottom: Color) {
        self.background = Some(Background::Gradient(top, bottom));
    }

    pub(crate) fn set_outline(&mut self, color: Color) {
        self.outline = Some(color);
    }

    pub(crate) fn set_elevation(&mut self, depth: u8) {
        self.elevation = depth;
    }

    pub(crate) fn set_pressed_overlay(&mut self, color: Color, coverage: u8) {
        self.pressed_overlay = Some((color, coverage));
    }

    pub(crate) fn set_rounded(&mut self, radius: usize) {
        self.radius = radius;
    }

    pub(crate) fn set_content_max_width(&mut self, width: usize) {
        self.content_max_width = Some(width);
    }

    pub(crate) fn set_padding(&mut self, pixels: usize) {
        self.padding = Some(pixels);
    }

    pub(crate) fn set_gap(&mut self, pixels: usize) {
        self.gap = Some(pixels);
    }

    pub(crate) fn set_flex(&mut self, weight: u32) {
        self.flex = Some(weight);
    }

    pub(crate) fn set_main_alignment(&mut self, alignment: MainAxisAlignment) {
        self.main_alignment = Some(alignment);
    }

    pub(crate) fn set_cross_alignment(&mut self, alignment: CrossAxisAlignment) {
        self.cross_alignment = Some(alignment);
    }

    pub(crate) fn set_stretch(&mut self) {
        self.stretch = true;
    }

    fn layer_options_or_default(&mut self) -> &mut LayerOptions {
        self.layer_options.get_or_insert_with(LayerOptions::default)
    }

    pub(crate) fn set_opacity(&mut self, opacity: u8) {
        self.layer_options_or_default().opacity = opacity;
    }

    pub(crate) fn set_blur(&mut self, sigma: f32) {
        self.layer_options_or_default().filter = Some(ImageFilter::GaussianBlur { sigma });
    }

    pub(crate) fn set_backdrop_blur(&mut self, sigma: f32) {
        self.backdrop_blur = Some(sigma);
    }

    pub(crate) fn set_blend_mode(&mut self, mode: BlendMode) {
        self.layer_options_or_default().blend_mode = mode;
    }

    pub(crate) fn set_drop_shadow(
        &mut self,
        color: ColorA,
        offset: Vector,
        blur_sigma: f32,
        spread: f32,
    ) {
        self.layer_options_or_default().filter = Some(ImageFilter::DropShadow {
            color,
            offset,
            blur_sigma,
            spread,
        });
    }

    /// Aplica los modificadores en el orden documentado del módulo.
    pub(crate) fn apply(self, view: View) -> View {
        let view = match self.background {
            Some(Background::Solid(color)) => view.background(color),
            Some(Background::Gradient(top, bottom)) => view.gradient(top, bottom),
            None => view,
        };
        let view = match self.outline {
            Some(color) => view.outline(color),
            None => view,
        };
        let view = if self.elevation > 0 {
            view.elevation(self.elevation)
        } else {
            view
        };
        let view = match self.pressed_overlay {
            Some((color, coverage)) => view.pressed_overlay(color, coverage),
            None => view,
        };
        let view = if self.radius > 0 {
            view.rounded(self.radius)
        } else {
            view
        };
        let view = match self.content_max_width {
            Some(width) => view.content_max_width(width),
            None => view,
        };
        let view = match self.padding {
            Some(pixels) => view.padding(pixels),
            None => view,
        };
        let view = match self.gap {
            Some(pixels) => view.gap(pixels),
            None => view,
        };
        let view = match self.flex {
            Some(weight) => view.flex(weight),
            None => view,
        };
        let view = match self.main_alignment {
            Some(alignment) => view.main_alignment(alignment),
            None => view,
        };
        let view = match self.cross_alignment {
            Some(alignment) => view.cross_alignment(alignment),
            None => view,
        };
        let view = if self.stretch { view.stretch() } else { view };
        // Visual effects last (they wrap the finished subtree;
        // layout and hit-testing do not depend on them).
        let view = match self.layer_options {
            Some(options) => if options.opacity != 255 {
                view.opacity(options.opacity)
            } else {
                view
            }
            .blend_mode(options.blend_mode),
            None => view,
        };
        let view = match self.layer_options.and_then(|o| o.filter) {
            Some(ImageFilter::GaussianBlur { sigma }) => view.blur(sigma),
            Some(ImageFilter::DropShadow {
                color,
                offset,
                blur_sigma,
                spread,
            }) => view.drop_shadow(color, offset, blur_sigma, spread),
            None => view,
        };
        match self.backdrop_blur {
            Some(sigma) => view.backdrop_blur(sigma),
            None => view,
        }
    }
}

/// Genera los setters de modificador de caja sobre un campo
/// `modifiers: ViewModifiers`. Sin `gap`/`spacing`: esos solo
/// tienen efecto en pilas (columnas/filas).
macro_rules! box_modifiers {
    () => {
        pub fn background(mut self, color: $crate::Color) -> Self {
            self.modifiers.set_background(color);
            self
        }

        pub fn gradient(mut self, top: $crate::Color, bottom: $crate::Color) -> Self {
            self.modifiers.set_gradient(top, bottom);
            self
        }

        pub fn outline(mut self, color: $crate::Color) -> Self {
            self.modifiers.set_outline(color);
            self
        }

        pub fn elevation(mut self, depth: u8) -> Self {
            self.modifiers.set_elevation(depth);
            self
        }

        /// Group opacity of this node's layer (visual only).
        pub fn opacity(mut self, opacity: u8) -> Self {
            self.modifiers.set_opacity(opacity);
            self
        }

        /// Gaussian blur of this node's layer (logical sigma).
        pub fn blur(mut self, sigma: f32) -> Self {
            self.modifiers.set_blur(sigma);
            self
        }

        /// Experimental backdrop blur behind this node.
        pub fn backdrop_blur(mut self, sigma: f32) -> Self {
            self.modifiers.set_backdrop_blur(sigma);
            self
        }

        /// Blend mode of this node's layer onto its parent.
        pub fn blend_mode(mut self, mode: $crate::core::BlendMode) -> Self {
            self.modifiers.set_blend_mode(mode);
            self
        }

        /// Advanced drop shadow behind this node's layer.
        pub fn drop_shadow(
            mut self,
            color: $crate::core::ColorA,
            offset: $crate::core::Vector,
            blur_sigma: f32,
            spread: f32,
        ) -> Self {
            self.modifiers
                .set_drop_shadow(color, offset, blur_sigma, spread);
            self
        }

        pub fn pressed_overlay(mut self, color: $crate::Color, coverage: u8) -> Self {
            self.modifiers.set_pressed_overlay(color, coverage);
            self
        }

        pub fn rounded(mut self, radius: usize) -> Self {
            self.modifiers.set_rounded(radius);
            self
        }

        pub fn content_max_width(mut self, width: usize) -> Self {
            self.modifiers.set_content_max_width(width);
            self
        }

        pub fn padding(mut self, pixels: usize) -> Self {
            self.modifiers.set_padding(pixels);
            self
        }

        pub fn flex(mut self, weight: u32) -> Self {
            self.modifiers.set_flex(weight);
            self
        }

        pub fn stretch(mut self) -> Self {
            self.modifiers.set_stretch();
            self
        }
    };
}

/// Como `box_modifiers!` más `gap`/`spacing` para pilas.
macro_rules! stack_modifiers {
    () => {
        pub fn background(mut self, color: $crate::Color) -> Self {
            self.modifiers.set_background(color);
            self
        }

        pub fn gradient(mut self, top: $crate::Color, bottom: $crate::Color) -> Self {
            self.modifiers.set_gradient(top, bottom);
            self
        }

        pub fn outline(mut self, color: $crate::Color) -> Self {
            self.modifiers.set_outline(color);
            self
        }

        pub fn elevation(mut self, depth: u8) -> Self {
            self.modifiers.set_elevation(depth);
            self
        }

        /// Group opacity of this node's layer (visual only).
        pub fn opacity(mut self, opacity: u8) -> Self {
            self.modifiers.set_opacity(opacity);
            self
        }

        /// Gaussian blur of this node's layer (logical sigma).
        pub fn blur(mut self, sigma: f32) -> Self {
            self.modifiers.set_blur(sigma);
            self
        }

        /// Experimental backdrop blur behind this node.
        pub fn backdrop_blur(mut self, sigma: f32) -> Self {
            self.modifiers.set_backdrop_blur(sigma);
            self
        }

        /// Blend mode of this node's layer onto its parent.
        pub fn blend_mode(mut self, mode: $crate::core::BlendMode) -> Self {
            self.modifiers.set_blend_mode(mode);
            self
        }

        /// Advanced drop shadow behind this node's layer.
        pub fn drop_shadow(
            mut self,
            color: $crate::core::ColorA,
            offset: $crate::core::Vector,
            blur_sigma: f32,
            spread: f32,
        ) -> Self {
            self.modifiers
                .set_drop_shadow(color, offset, blur_sigma, spread);
            self
        }

        pub fn pressed_overlay(mut self, color: $crate::Color, coverage: u8) -> Self {
            self.modifiers.set_pressed_overlay(color, coverage);
            self
        }

        pub fn rounded(mut self, radius: usize) -> Self {
            self.modifiers.set_rounded(radius);
            self
        }

        pub fn content_max_width(mut self, width: usize) -> Self {
            self.modifiers.set_content_max_width(width);
            self
        }

        pub fn padding(mut self, pixels: usize) -> Self {
            self.modifiers.set_padding(pixels);
            self
        }

        /// Separación entre hijos; alias de `gap` en pilas.
        pub fn spacing(mut self, pixels: usize) -> Self {
            self.modifiers.set_gap(pixels);
            self
        }

        pub fn gap(mut self, pixels: usize) -> Self {
            self.modifiers.set_gap(pixels);
            self
        }

        pub fn flex(mut self, weight: u32) -> Self {
            self.modifiers.set_flex(weight);
            self
        }

        pub fn stretch(mut self) -> Self {
            self.modifiers.set_stretch();
            self
        }

        pub fn main_alignment(mut self, alignment: $crate::MainAxisAlignment) -> Self {
            self.modifiers.set_main_alignment(alignment);
            self
        }

        pub fn cross_alignment(mut self, alignment: $crate::CrossAxisAlignment) -> Self {
            self.modifiers.set_cross_alignment(alignment);
            self
        }
    };
}

pub(crate) use box_modifiers;
pub(crate) use stack_modifiers;
