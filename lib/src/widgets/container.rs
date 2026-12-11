use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Widget, container};
use crate::View;

/// Contenedor declarativo de un solo hijo, con los modificadores
/// de `View` respaldados por el motor. Equivale a la función
/// `container` (columna estirada con un hijo) más modificadores.
pub struct Container {
    child: Option<View>,
    modifiers: ViewModifiers,
}

impl Default for Container {
    fn default() -> Self {
        Self::new()
    }
}

impl Container {
    pub fn new() -> Self {
        Self {
            child: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Fija el hijo; un segundo `child` lo sustituye.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        self.modifiers.apply(container(child))
    }
}

impl Widget for Container {
    fn build(self) -> View {
        Container::build(self)
    }
}
