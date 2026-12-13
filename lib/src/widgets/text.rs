use super::Widget;
use crate::{
    Color, Content, FontFamily, FontStyle, FontWeight, FontWidth, TextAlign, TextStyle, TextWrap,
    View,
};

/// Texto proporcional. Empieza con Roboto y el estilo de cuerpo
/// predeterminado del motor tipográfico (14 px, regular).
pub struct Text {
    value: String,
    style: TextStyle,
    color: Color,
    family: FontFamily,
    wrap: TextWrap,
    align: TextAlign,
    heading: bool,
}

impl Text {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            style: TextStyle::default(),
            color: Color(22, 47, 43),
            family: FontFamily::default(),
            wrap: TextWrap::None,
            align: TextAlign::Start,
            heading: false,
        }
    }

    /// Marks this text as a heading for accessibility
    /// semantics (Phase 07G role `Heading` instead of
    /// plain `Text`); visual styling is unchanged.
    pub fn heading(mut self) -> Self {
        self.heading = true;
        self
    }

    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Tamaño en píxeles lógicos (independiente de la densidad física).
    pub fn size(mut self, size: f32) -> Self {
        self.style.size = size;
        self
    }

    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.style = self.style.weight(weight);
        self
    }

    pub fn font_style(mut self, style: FontStyle) -> Self {
        self.style = self.style.style(style);
        self
    }

    pub fn font_width(mut self, width: FontWidth) -> Self {
        self.style = self.style.width(width);
        self
    }

    pub fn letter_spacing(mut self, spacing: f32) -> Self {
        self.style = self.style.letter_spacing(spacing);
        self
    }

    /// Multiplicador de interlineado sobre el tamaño.
    pub fn line_height(mut self, height: f32) -> Self {
        self.style = self.style.line_height(height);
        self
    }

    /// Ajuste de línea al ancho disponible (`Word`/`Character`);
    /// sin llamar, `None` (comportamiento histórico: una línea).
    pub fn wrap(mut self, wrap: TextWrap) -> Self {
        self.wrap = wrap;
        self
    }

    /// Alineación de cada línea dentro del ancho asignado
    /// (solo observable con wrapping o ancho asignado mayor).
    pub fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.family = family;
        self
    }

    pub fn build(self) -> View {
        let desc = crate::widgets::SemanticsDesc::new(if self.heading {
            crate::widgets::AccessibilityRole::Heading
        } else {
            crate::widgets::AccessibilityRole::Text
        })
        .label(self.value.clone());
        View::new(Content::Typography {
            value: self.value,
            color: self.color,
            style: self.style,
            family: self.family,
            wrap: self.wrap,
            align: self.align,
        })
        .semantics(desc)
    }
}

impl From<Text> for View {
    fn from(widget: Text) -> Self {
        widget.build()
    }
}

impl Widget for Text {
    fn build(self) -> View {
        // `Text::build` inherente vía cualificación explícita.
        Text::build(self)
    }
}
