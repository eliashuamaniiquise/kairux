use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Button, Column, Expanded, Row, Widget};
use crate::{ButtonId, CrossAxisAlignment, View};

/// Fila de lista reutilizable: `leading` opcional, columna
/// `title`/`subtitle` (cualquiera puede faltar) y `trailing`
/// opcional. Sin dimensiones fijas: se dimensiona al contenido
/// y al ancho disponible (el título se expande con flex).
///
/// Con `.id(ButtonId)` la fila completa es un botón del sistema
/// existente (click → `Application::on_click`); sin id, es una
/// fila inerte. Padding por defecto: 8 lógicos.
pub struct ListTile {
    leading: Option<View>,
    title: Option<View>,
    subtitle: Option<View>,
    trailing: Option<View>,
    id: Option<ButtonId>,
    spacing: usize,
    modifiers: ViewModifiers,
}

impl Default for ListTile {
    fn default() -> Self {
        Self::new()
    }
}

impl ListTile {
    pub fn new() -> Self {
        Self {
            leading: None,
            title: None,
            subtitle: None,
            trailing: None,
            id: None,
            spacing: 12,
            modifiers: ViewModifiers::with_surface(None, 8, 0),
        }
    }

    pub fn leading(mut self, leading: impl Widget) -> Self {
        self.leading = Some(leading.build());
        self
    }

    pub fn title(mut self, title: impl Widget) -> Self {
        self.title = Some(title.build());
        self
    }

    pub fn subtitle(mut self, subtitle: impl Widget) -> Self {
        self.subtitle = Some(subtitle.build());
        self
    }

    pub fn trailing(mut self, trailing: impl Widget) -> Self {
        self.trailing = Some(trailing.build());
        self
    }

    /// Separación entre ranuras (leading/columna/trailing).
    pub fn spacing(mut self, spacing: usize) -> Self {
        self.spacing = spacing;
        self
    }

    /// Identidad interactiva: toda la fila actúa como botón.
    pub fn id(mut self, id: ButtonId) -> Self {
        self.id = Some(id);
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let mut texts = Column::new().gap(2);
        let mut has_text = false;
        if let Some(title) = self.title {
            texts = texts.child(title);
            has_text = true;
        }
        if let Some(subtitle) = self.subtitle {
            texts = texts.child(subtitle);
            has_text = true;
        }

        let mut row = Row::new()
            .spacing(self.spacing)
            .cross_alignment(CrossAxisAlignment::Center);
        if let Some(leading) = self.leading {
            row = row.child(leading);
        }
        if has_text {
            row = row.child(Expanded::new(texts));
        }
        if let Some(trailing) = self.trailing {
            row = row.child(trailing);
        }
        let inner = row.build();

        match self.id {
            Some(id) => {
                let button = Button::new("").id(id).child(inner);
                self.modifiers.apply(button.build())
            }
            None => {
                let surface = super::container(inner);
                self.modifiers.apply(surface)
            }
        }
    }
}

impl Widget for ListTile {
    fn build(self) -> View {
        ListTile::build(self)
    }
}
