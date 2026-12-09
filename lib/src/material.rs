//! Roles de color y tipografía inspirados en Material 3.
use crate::{ButtonId, Color, FontFamily, TextStyle, View, button, widgets::Text};
mod scaffold;

pub use scaffold::{MaterialApp, Scaffold};

#[derive(Clone, Copy)]
pub struct ColorScheme {
    pub surface: Color,
    pub on_surface: Color,
    pub on_surface_variant: Color,
    pub elevated: Color,
    pub primary: Color,
    pub on_primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,
    pub tertiary_container: Color,
    pub on_tertiary_container: Color,
}

#[derive(Clone, Copy)]
pub struct MaterialTheme {
    pub colors: ColorScheme,
    pub typography: Typography,
}

#[derive(Clone, Copy)]
pub struct Typography {
    pub family: FontFamily,
    pub display: TextStyle,
    pub headline: TextStyle,
    pub title: TextStyle,
    pub body: TextStyle,
    pub label: TextStyle,
    pub supporting: TextStyle,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            family: FontFamily::default(),
            display: TextStyle::Figure,
            headline: TextStyle::Heading,
            title: TextStyle::Name,
            body: TextStyle::Body,
            label: TextStyle::Label,
            supporting: TextStyle::Small,
        }
    }
}

impl MaterialTheme {
    pub fn light() -> Self {
        Self {
            typography: Typography::default(),
            colors: ColorScheme {
                surface: Color(241, 244, 240),
                on_surface: Color(22, 47, 43),
                on_surface_variant: Color(76, 101, 94),
                elevated: Color(255, 255, 255),
                primary: Color(24, 70, 58),
                on_primary: Color(255, 255, 255),
                primary_container: Color(223, 237, 228),
                on_primary_container: Color(24, 70, 58),
                secondary_container: Color(38, 86, 73),
                on_secondary_container: Color(219, 241, 227),
                tertiary_container: Color(248, 235, 208),
                on_tertiary_container: Color(125, 79, 27),
            },
        }
    }

    pub fn dark() -> Self {
        Self {
            typography: Typography::default(),
            colors: ColorScheme {
                surface: Color(17, 27, 24),
                on_surface: Color(230, 240, 232),
                on_surface_variant: Color(169, 195, 182),
                elevated: Color(31, 47, 42),
                primary: Color(169, 219, 196),
                on_primary: Color(19, 48, 36),
                primary_container: Color(43, 76, 61),
                on_primary_container: Color(216, 245, 226),
                secondary_container: Color(51, 88, 72),
                on_secondary_container: Color(224, 244, 230),
                tertiary_container: Color(81, 61, 33),
                on_tertiary_container: Color(255, 222, 173),
            },
        }
    }

    pub fn with_font_family(mut self, family: FontFamily) -> Self {
        self.typography.family = family;
        self
    }

    pub fn styled_text(&self, value: impl Into<String>, style: TextStyle, color: Color) -> View {
        Text::new(value)
            .font_family(self.typography.family)
            .style(style)
            .color(color)
            .build()
    }

    pub fn text(&self, value: impl Into<String>) -> View {
        self.styled_text(value, self.typography.body, self.colors.on_surface)
    }

    pub fn filled_tonal_button(&self, id: ButtonId, label: impl Into<String>) -> View {
        self.tonal_button(
            id,
            self.styled_text(
                label,
                self.typography.label,
                self.colors.on_primary_container,
            ),
        )
    }

    pub fn tonal_button(&self, id: ButtonId, child: View) -> View {
        button(id, child)
            .background(self.colors.primary_container)
            .pressed_overlay(self.colors.on_primary_container, 46)
            .rounded(12)
            .padding(14)
            .stretch()
    }
}
