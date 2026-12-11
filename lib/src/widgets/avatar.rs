use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Align, SizedBox, Text, Widget};
use crate::{Color, View};

/// Avatar circular básico: iniciales centradas sobre un fondo
/// redondeado (radio = mitad del tamaño por defecto). Sin
/// imágenes ni recursos externos: el contenido son las
/// iniciales que pase el llamador, o un hijo arbitrario con
/// `.child(w)`. Tamaño por defecto: 40 lógicos.
pub struct Avatar {
    initials: String,
    custom: Option<View>,
    size: usize,
    background: Color,
    text_color: Color,
    modifiers: ViewModifiers,
}

impl Default for Avatar {
    fn default() -> Self {
        Self::new("")
    }
}

impl Avatar {
    pub fn new(initials: impl Into<String>) -> Self {
        Self {
            initials: initials.into(),
            custom: None,
            size: 40,
            background: Color(110, 110, 140),
            text_color: Color(255, 255, 255),
            modifiers: ViewModifiers::default(),
        }
    }

    /// Diámetro en píxeles lógicos.
    pub fn size(mut self, size: usize) -> Self {
        self.size = size.max(1);
        self
    }

    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = color;
        self
    }

    /// Contenido arbitrario centrado; sustituye a las iniciales.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.custom = Some(child.build());
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let content = match self.custom {
            Some(view) => view,
            None => Text::new(self.initials)
                .style(crate::TextStyle::new((self.size as f32 * 0.4).max(8.0)))
                .color(self.text_color)
                .build(),
        };
        let radius = self.size / 2;
        let view = SizedBox::new()
            .size(self.size, self.size)
            .child(Align::center(content))
            .background(self.background)
            .rounded(radius)
            .build();
        self.modifiers.apply(view)
    }
}

impl Widget for Avatar {
    fn build(self) -> View {
        Avatar::build(self)
    }
}
