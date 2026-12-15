use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Text, Widget, container};
use crate::{Color, TextStyle, View};

/// Standalone compact indicator (pill with short text or a
/// number). It does not overlay other widgets: it is composed
/// as just another child in rows/columns. Red on white,
/// padding 4, and pill radius by default.
pub struct Badge {
    label: String,
    text_color: Color,
    modifiers: ViewModifiers,
}

impl Badge {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            text_color: Color(255, 255, 255),
            modifiers: ViewModifiers::with_surface(Some(Color(200, 30, 30)), 4, 999),
        }
    }

    /// Numeric badge.
    pub fn count(count: u32) -> Self {
        Self::new(count.to_string())
    }

    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = color;
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let content = Text::new(self.label)
            .style(TextStyle::new(11.0).weight(crate::FontWeight::Bold))
            .color(self.text_color)
            .build();
        self.modifiers.apply(container(content))
    }
}

impl Widget for Badge {
    fn build(self) -> View {
        Badge::build(self)
    }
}
