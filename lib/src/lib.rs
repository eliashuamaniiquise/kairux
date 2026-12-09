pub mod app;
mod font;
mod frame;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod material;
mod motion;
mod state;
mod typeface;
pub mod widgets;
#[cfg(target_os = "windows")]
pub mod windows;

pub use app::launch as run_app;
pub use frame::Frame;
pub use motion::Transition;
pub use state::State;
pub use typeface::{FontFamily, TextStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

impl Color {
    /// Mezcla dos colores RGB con una cobertura de 0 a 255.
    pub fn mix(self, overlay: Self, coverage: u8) -> Self {
        let coverage = u16::from(coverage);
        let channel = |from, to| {
            ((u16::from(from) * (255 - coverage) + u16::from(to) * coverage + 127) / 255) as u8
        };
        Self(
            channel(self.0, overlay.0),
            channel(self.1, overlay.1),
            channel(self.2, overlay.2),
        )
    }
}

/// Identificador estable y único para cada botón dentro de una vista.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonId(pub u64);

/// Identificador estable para conservar el desplazamiento de un contenedor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScrollId(pub u64);

#[derive(Clone, Copy)]
enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    fn orient(self, along: usize, across: usize) -> (usize, usize) {
        match self {
            Self::Horizontal => (along, across),
            Self::Vertical => (across, along),
        }
    }
}

enum Flow {
    Fixed(Axis),
    RowOrColumn,
}

enum Content {
    Stack(Flow, Vec<View>),
    Scroll(ScrollId, Box<View>),
    Box {
        child: Box<View>,
        width: Option<usize>,
        height: Option<usize>,
        center: bool,
    },
    Typography {
        value: String,
        color: Color,
        style: TextStyle,
        family: FontFamily,
    },
    Reveal(u16, Box<View>),
    Text {
        value: String,
        color: Color,
        scale: usize,
    },
}

/// Una vista que puede anidarse en cualquier contenedor.
pub struct View {
    content: Content,
    background: Option<Color>,
    gradient_end: Option<Color>,
    outline: Option<Color>,
    elevation: u8,
    pressed_overlay: Option<(Color, u8)>,
    button: Option<ButtonId>,
    padding: usize,
    gap: usize,
    flex: u32,
    stretch: bool,
    radius: usize,
    content_max_width: Option<usize>,
}

impl View {
    fn new(content: Content) -> Self {
        Self {
            content,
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
            radius: 0,
            content_max_width: None,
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
    pub fn stretch(mut self) -> Self {
        self.stretch = true;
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

/// Texto proporcional con suavizado de bordes y estilos tipográficos integrados.
pub fn typography(value: impl Into<String>, style: TextStyle, color: Color) -> View {
    widgets::Text::new(value).style(style).color(color).build()
}

pub fn text(value: impl Into<String>, color: Color) -> View {
    text_scaled(value, color, 1)
}

/// Dibuja el texto con bloques de `scale` píxeles por cada píxel del glifo.
/// Una escala de cero equivale a uno.
pub fn text_scaled(value: impl Into<String>, color: Color, scale: usize) -> View {
    View::new(Content::Text {
        value: value.into(),
        color,
        scale: scale.max(1),
    })
}

/// Un botón con contenido personalizable, incluidos otros componentes de presentación.
pub fn button(id: ButtonId, child: View) -> View {
    let mut view = column([child]).padding(4).background(Color(90, 224, 190));
    view.button = Some(id);
    view
}
