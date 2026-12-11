use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Text, Widget};
use crate::{ButtonId, Color, TextStyle, View};

/// Botón declarativo.
///
/// La identidad es siempre explícita (`id`): no se generan IDs
/// automáticos. Sin `id`, el resultado es un contenedor con el
/// mismo contenido pero sin zona de click (la aplicación no
/// recibirá `on_click`). El texto por defecto es el de
/// `Text::new` (Roboto regular 14), estilizables con
/// `text_style`/`text_color`; `child` sustituye el contenido.
pub struct Button {
    id: Option<ButtonId>,
    label: String,
    label_style: TextStyle,
    label_color: Color,
    custom: Option<View>,
    modifiers: ViewModifiers,
}

impl Button {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            id: None,
            label: label.into(),
            label_style: TextStyle::default(),
            label_color: Color(22, 47, 43),
            custom: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Identidad estable del botón (destino de `Application::on_click`).
    pub fn id(mut self, id: ButtonId) -> Self {
        self.id = Some(id);
        self
    }

    /// Contenido personalizado; sustituye a la etiqueta de texto.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.custom = Some(child.build());
        self
    }

    /// Estilo tipográfico de la etiqueta (ignorado si hay `child`).
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.label_style = style;
        self
    }

    /// Color de la etiqueta (ignorado si hay `child`).
    pub fn text_color(mut self, color: Color) -> Self {
        self.label_color = color;
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let content = match self.custom {
            Some(view) => view,
            None => Text::new(self.label)
                .style(self.label_style)
                .color(self.label_color)
                .build(),
        };
        let base = match self.id {
            Some(id) => crate::button(id, content),
            None => crate::column([content]),
        };
        self.modifiers.apply(base)
    }
}

impl Widget for Button {
    fn build(self) -> View {
        Button::build(self)
    }
}
