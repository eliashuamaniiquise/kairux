use super::modifiers::{ViewModifiers, box_modifiers};
use super::Widget;
use crate::{ScrollId, View};

/// Región de desplazamiento vertical declarativa.
///
/// La identidad es siempre explícita (`ScrollId` en el
/// constructor): no se generan IDs automáticos. Equivale a la
/// función `vertical_scroll` más modificadores; en una columna
/// se le asigna altura con `flex(1)` como hasta ahora.
pub struct VerticalScroll {
    id: ScrollId,
    child: Option<View>,
    modifiers: ViewModifiers,
}

impl VerticalScroll {
    pub fn new(id: ScrollId) -> Self {
        Self {
            id,
            child: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Fija el contenido desplazable; un segundo `child` lo sustituye.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        self.modifiers.apply(crate::vertical_scroll(self.id, child))
    }
}

impl Widget for VerticalScroll {
    fn build(self) -> View {
        VerticalScroll::build(self)
    }
}
