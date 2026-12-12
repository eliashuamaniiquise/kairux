//! Representación declarativa de vistas.
//!
//! `View` describe estructura, modificadores y contenido sin
//! implementar pintura ni medición: eso pertenece al motor
//! (`frame`). La dependencia hacia `typography` es real y
//! deliberada: el contenido de texto transporta `TextStyle` y
//! `FontFamily` del motor tipográfico. Typography no depende
//! del núcleo, así que la dirección es acíclica.
//!
//! No existe un tipo de restricciones dedicado: las
//! restricciones de layout se expresan hoy como modificadores
//! de `View` (`padding`, `gap`, `flex`, `stretch`,
//! `content_max_width`) y como dimensiones opcionales de
//! `Content::Box`. Crear un módulo de constraints sin un tipo
//! que lo habite sería una abstracción vacía.

use super::{
    Axis, BlendMode, Color, ColorA, CrossAxisAlignment, HorizontalAlignment, ImageFilter,
    LayerOptions, MainAxisAlignment, Vector, VerticalAlignment,
};
use crate::typography::{FontFamily, TextAlign, TextStyle, TextWrap};

/// Identificador estable y único para cada botón dentro de una vista.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonId(pub u64);

/// Identificador estable para conservar el desplazamiento de un contenedor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScrollId(pub u64);

#[derive(Clone, Copy)]
pub(crate) enum Flow {
    Fixed(Axis),
    RowOrColumn,
}

pub(crate) enum Content {
    Image(crate::widgets::RgbImage, usize, usize, u8),
    Stack(Flow, Vec<View>),
    Scroll(ScrollId, Box<View>),
    Box {
        child: Box<View>,
        width: Option<usize>,
        height: Option<usize>,
        min_width: Option<usize>,
        max_width: Option<usize>,
        min_height: Option<usize>,
        max_height: Option<usize>,
        halign: HorizontalAlignment,
        valign: VerticalAlignment,
    },
    Typography {
        value: String,
        color: Color,
        style: TextStyle,
        family: FontFamily,
        /// Ajuste de línea (defecto histórico: sin wrapping).
        wrap: TextWrap,
        align: TextAlign,
    },
    Reveal(u16, Box<View>),
    /// Campo de edición de una línea (Fase 8.7.3): instantánea
    /// del controlador en tiempo de construcción. El motor
    /// mide con la misma configuración tipográfica que el
    /// texto plano y deriva posiciones del cursor de los glifos.
    TextField {
        text: String,
        color: Color,
        placeholder: Option<String>,
        style: TextStyle,
        family: FontFamily,
        /// `(inicio, fin)` en bytes UTF-8 (ordenados).
        selection: (usize, usize),
        /// Offset del cursor si el campo está enfocado.
        cursor: Option<usize>,
        /// Desplazamiento horizontal preferido (celdas lógicas);
        /// Engine lo clampea y garantiza el cursor visible.
        scroll_x: usize,
        placeholder_color: Color,
        selection_color: Color,
        cursor_color: Color,
    },
    /// Custom vector painting: `measure()` reserves the
    /// logical box during layout; `paint()` records commands
    /// through a `PaintSink` during composition (see
    /// `crate::core::CustomPaint`).
    Custom(std::sync::Arc<dyn super::CustomPaint>),
}

/// Una vista que puede anidarse en cualquier contenedor.
pub struct View {
    pub(crate) content: Content,
    live_region: Option<String>,
    pub(crate) background: Option<Color>,
    pub(crate) gradient_end: Option<Color>,
    pub(crate) outline: Option<Color>,
    pub(crate) elevation: u8,
    pub(crate) pressed_overlay: Option<(Color, u8)>,
    pub(crate) button: Option<ButtonId>,
    pub(crate) padding: usize,
    pub(crate) gap: usize,
    pub(crate) flex: u32,
    pub(crate) stretch: bool,
    pub(crate) main_alignment: MainAxisAlignment,
    pub(crate) cross_alignment: CrossAxisAlignment,
    pub(crate) radius: usize,
    pub(crate) content_max_width: Option<usize>,
    /// Marca de scroll virtualizado (la pone `VirtualList`):
    /// al cambiar su offset, el Runtime reconstruye la raíz
    /// para repoblar la ventana de filas.
    pub(crate) virtualized: bool,
    /// Offscreen-layer options (group opacity / blend mode /
    /// filter) applied by the compositor around this node's
    /// whole subtree. `None` = no layer (the default, zero cost).
    pub(crate) layer_options: Option<LayerOptions>,
    /// Backdrop blur sigma (logical px) over this node's rect;
    /// `None` = disabled.
    pub(crate) backdrop_blur: Option<f32>,
}

impl View {
    /// Mark a subtree as replaceable by a layout with the same name.
    pub fn live_region(mut self, name: impl Into<String>) -> Self {
        self.live_region = Some(name.into());
        self
    }

    pub(crate) fn default_live_region(mut self, name: &str) -> Self {
        if self.live_region.is_none() {
            self.live_region = Some(name.to_owned());
        }
        self
    }

    pub(crate) fn find_live_region(&mut self, name: &str) -> Option<&mut Self> {
        if self.live_region.as_deref() == Some(name) {
            return Some(self);
        }
        match &mut self.content {
            Content::Stack(_, children) => children
                .iter_mut()
                .find_map(|child| child.find_live_region(name)),
            Content::Scroll(_, child) | Content::Box { child, .. } | Content::Reveal(_, child) => {
                child.find_live_region(name)
            }
            _ => None,
        }
    }
    pub(crate) fn replace_live_text(&mut self, before: &str, after: &str) -> bool {
        match &mut self.content {
            Content::Typography { value, .. } if value == before => {
                *value = after.to_owned();
                true
            }
            Content::Stack(_, children) => children.iter_mut().fold(false, |changed, child| {
                child.replace_live_text(before, after) | changed
            }),
            Content::Scroll(_, child) | Content::Box { child, .. } | Content::Reveal(_, child) => {
                child.replace_live_text(before, after)
            }
            _ => false,
        }
    }

    pub(crate) fn count_live_text(&self, text: &str) -> usize {
        match &self.content {
            Content::Typography { value, .. } => usize::from(value == text),
            Content::Stack(_, children) => children
                .iter()
                .map(|child| child.count_live_text(text))
                .sum(),
            Content::Scroll(_, child) | Content::Box { child, .. } | Content::Reveal(_, child) => {
                child.count_live_text(text)
            }
            _ => 0,
        }
    }

    pub(crate) fn new(content: Content) -> Self {
        Self {
            content,
            live_region: None,
            background: None,
            gradient_end: None,
            outline: None,
            elevation: 0,
            pressed_overlay: None,
            button: None,
            padding: 0,
            gap: 0,
            flex: 0,
            stretch: false,
            main_alignment: MainAxisAlignment::Start,
            cross_alignment: CrossAxisAlignment::Start,
            radius: 0,
            content_max_width: None,
            virtualized: false,
            layer_options: None,
            backdrop_blur: None,
        }
    }

    /// Marca esta vista como región de scroll virtualizada.
    pub(crate) fn mark_virtualized(mut self) -> Self {
        self.virtualized = true;
        self
    }

    /// ¿Contiene esta vista una región virtualizada con este id?
    pub fn contains_virtual_scroll(&self, id: ScrollId) -> bool {
        match &self.content {
            Content::Scroll(scroll_id, child) => {
                (self.virtualized && *scroll_id == id) || child.contains_virtual_scroll(id)
            }
            Content::Stack(_, children) => children
                .iter()
                .any(|child| child.contains_virtual_scroll(id)),
            Content::Box { child, .. } => child.contains_virtual_scroll(id),
            Content::Reveal(_, child) => child.contains_virtual_scroll(id),
            Content::Typography { .. }
            | Content::TextField { .. }
            | Content::Image(..)
            | Content::Custom(_) => false,
        }
    }

    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self.gradient_end = None;
        self
    }

    /// Fondo vertical entre dos colores.
    pub fn gradient(mut self, top: Color, bottom: Color) -> Self {
        self.background = Some(top);
        self.gradient_end = Some(bottom);
        self
    }

    /// Trazo de un píxel en el borde interior del fondo.
    pub fn outline(mut self, color: Color) -> Self {
        self.outline = Some(color);
        self
    }

    /// Sombra suave alrededor del fondo. Cero desactiva la elevación.
    pub fn elevation(mut self, depth: u8) -> Self {
        self.elevation = depth;
        self
    }

    fn layer_options_or_default(&mut self) -> &mut LayerOptions {
        self.layer_options.get_or_insert_with(LayerOptions::default)
    }

    /// Group opacity (0..255): the node subtree renders into an
    /// offscreen layer and blends onto its parent once, at this
    /// opacity — overlapping children do not double-blend.
    /// Visual only: layout and hit-testing are unchanged (the
    /// interactive area stays the layout rect).
    pub fn opacity(mut self, opacity: u8) -> Self {
        self.layer_options_or_default().opacity = opacity;
        self
    }

    /// Separable Gaussian blur (logical sigma) applied to this
    /// node's finished layer. Visual only (see `opacity`).
    pub fn blur(mut self, sigma: f32) -> Self {
        self.layer_options_or_default().filter = Some(ImageFilter::GaussianBlur { sigma });
        self
    }

    /// Experimental backdrop blur: blurs the content already
    /// drawn behind this node's rect (region-sized cost).
    /// Visual only (see `opacity`).
    pub fn backdrop_blur(mut self, sigma: f32) -> Self {
        self.backdrop_blur = Some(sigma);
        self
    }

    /// Blend mode of this node's layer onto its parent.
    pub fn blend_mode(mut self, mode: BlendMode) -> Self {
        self.layer_options_or_default().blend_mode = mode;
        self
    }

    /// Advanced drop shadow behind this node's layer: colored
    /// silhouette, offset/spread in logical pixels, Gaussian
    /// blur. Complements (does not replace) `elevation`.
    pub fn drop_shadow(
        mut self,
        color: ColorA,
        offset: Vector,
        blur_sigma: f32,
        spread: f32,
    ) -> Self {
        self.layer_options_or_default().filter = Some(ImageFilter::DropShadow {
            color,
            offset,
            blur_sigma,
            spread,
        });
        self
    }

    /// Capa de color del fondo mientras el botón está presionado.
    pub fn pressed_overlay(mut self, color: Color, coverage: u8) -> Self {
        self.pressed_overlay = Some((color, coverage));
        self
    }

    /// Radio de las esquinas del fondo, en píxeles.
    pub fn rounded(mut self, radius: usize) -> Self {
        self.radius = radius;
        self
    }

    /// Limita el ancho del contenido de un contenedor vertical con scroll y lo centra.
    pub fn content_max_width(mut self, width: usize) -> Self {
        self.content_max_width = Some(width);
        self
    }

    pub fn padding(mut self, pixels: usize) -> Self {
        self.padding = pixels;
        self
    }

    /// Reparte el espacio adicional del eje principal según este peso.
    /// Un peso de cero conserva el tamaño intrínseco.
    pub fn flex(mut self, weight: u32) -> Self {
        self.flex = weight;
        self
    }

    /// Estira los hijos de una fila o columna en el eje transversal.
    /// Equivale a `cross_alignment(CrossAxisAlignment::Stretch)`.
    pub fn stretch(mut self) -> Self {
        self.stretch = true;
        self.cross_alignment = CrossAxisAlignment::Stretch;
        self
    }

    /// Distribución a lo largo del eje principal cuando sobra
    /// espacio y ningún hijo tiene `flex` que lo consuma.
    pub fn main_alignment(mut self, alignment: MainAxisAlignment) -> Self {
        self.main_alignment = alignment;
        self
    }

    /// Posición de los hijos en el eje transversal.
    pub fn cross_alignment(mut self, alignment: CrossAxisAlignment) -> Self {
        self.cross_alignment = alignment;
        self.stretch = alignment == CrossAxisAlignment::Stretch;
        self
    }

    pub fn gap(mut self, pixels: usize) -> Self {
        self.gap = pixels;
        self
    }
}

pub fn column(children: impl IntoIterator<Item = View>) -> View {
    View::new(Content::Stack(
        Flow::Fixed(Axis::Vertical),
        children.into_iter().collect(),
    ))
}

pub fn row(children: impl IntoIterator<Item = View>) -> View {
    View::new(Content::Stack(
        Flow::Fixed(Axis::Horizontal),
        children.into_iter().collect(),
    ))
}

/// Coloca los hijos en fila si caben en el ancho disponible y en columna si no.
pub fn row_or_column(children: impl IntoIterator<Item = View>) -> View {
    View::new(Content::Stack(
        Flow::RowOrColumn,
        children.into_iter().collect(),
    ))
}

/// Recorta el hijo al área visible y permite recorrerlo verticalmente.
/// En una columna, usa `flex` para asignarle altura. Como raíz ocupa el búfer.
pub fn vertical_scroll(id: ScrollId, child: View) -> View {
    View::new(Content::Scroll(id, Box::new(child)))
}

/// Un botón con contenido personalizable, incluidos otros componentes de presentación.
pub fn button(id: ButtonId, child: View) -> View {
    let mut view = column([child]).padding(4).background(Color(90, 224, 190));
    view.button = Some(id);
    view
}
