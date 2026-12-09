use crate::{Color, Content, FontFamily, TextStyle, View};

/// Texto proporcional. Empieza con Roboto y el estilo de cuerpo.
pub struct Text {
    value: String,
    style: TextStyle,
    color: Color,
    family: FontFamily,
}

impl Text {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            style: TextStyle::Body,
            color: Color(22, 47, 43),
            family: FontFamily::default(),
        }
    }

    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = style;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.family = family;
        self
    }

    pub fn build(self) -> View {
        View::new(Content::Typography {
            value: self.value,
            color: self.color,
            style: self.style,
            family: self.family,
        })
    }
}

impl From<Text> for View {
    fn from(widget: Text) -> Self {
        widget.build()
    }
}
