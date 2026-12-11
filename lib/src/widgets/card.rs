use super::modifiers::{ViewModifiers, box_modifiers};
use super::{ConstrainedBox, Widget, container};
use crate::{BoxConstraints, View};

/// Tarjeta no interactiva: superficie con fondo/radius/elevación
/// opcionales alrededor de un único hijo. No asigna identidad de
/// botón: para tarjetas clicables compón `Button` fuera o usa
/// `ListTile::id` en filas. Sin fondo por defecto (transparente).
pub struct Card {
    child: Option<View>,
    constraints: Option<BoxConstraints>,
    modifiers: ViewModifiers,
}

impl Default for Card {
    fn default() -> Self {
        Self::new()
    }
}

impl Card {
    pub fn new() -> Self {
        Self {
            child: None,
            constraints: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Fija el hijo; un segundo `child` lo sustituye.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    /// Acota el tamaño total de la tarjeta (tras su contenido).
    pub fn constraints(mut self, constraints: BoxConstraints) -> Self {
        self.constraints = Some(constraints);
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let inner = self.child.unwrap_or_else(|| crate::column([]));
        let inner = match self.constraints {
            Some(constraints) => ConstrainedBox::new(constraints).child(inner).build(),
            None => inner,
        };
        self.modifiers.apply(container(inner))
    }
}

impl Widget for Card {
    fn build(self) -> View {
        Card::build(self)
    }
}
