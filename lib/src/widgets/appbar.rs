use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Align, Expanded, Row, SizedBox, Widget};
use crate::{VerticalAlignment, View};

/// Barra superior con ranuras opcionales: `leading`, `title`
/// (expandido, empuja el resto a la derecha) y `trailing`
/// (normalmente una `Row` de acciones con `Button`s reales).
/// Sin identificador propio: la interacción vive en los botones
/// de las acciones. No calcula insets: el host define el área
/// segura y la barra se dibuja dentro de ella.
pub struct AppBar {
    leading: Option<View>,
    title: Option<View>,
    trailing: Option<View>,
    height: Option<usize>,
    modifiers: ViewModifiers,
}

impl Default for AppBar {
    fn default() -> Self {
        Self::new()
    }
}

impl AppBar {
    pub fn new() -> Self {
        Self {
            leading: None,
            title: None,
            trailing: None,
            height: None,
            modifiers: ViewModifiers::default(),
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

    pub fn trailing(mut self, trailing: impl Widget) -> Self {
        self.trailing = Some(trailing.build());
        self
    }

    /// Alto fijo de la barra; el contenido se centra en vertical.
    pub fn height(mut self, height: usize) -> Self {
        self.height = Some(height);
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let mut row = Row::new()
            .spacing(12)
            .cross_alignment(crate::CrossAxisAlignment::Center);
        if let Some(leading) = self.leading {
            row = row.child(leading);
        }
        match self.title {
            Some(title) => row = row.child(Expanded::new(title)),
            None => {
                if self.trailing.is_some() {
                    // Sin título, un flexible separa extremos.
                    row = row.child(super::Spacer::new());
                }
            }
        }
        if let Some(trailing) = self.trailing {
            row = row.child(trailing);
        }
        let bar = row.build();
        let bar = match self.height {
            Some(height) => SizedBox::new()
                .height(height)
                .child(Align::new(bar).vertical(VerticalAlignment::Center))
                .build(),
            None => bar,
        };
        self.modifiers.apply(bar)
    }
}

impl Widget for AppBar {
    fn build(self) -> View {
        AppBar::build(self)
    }
}
