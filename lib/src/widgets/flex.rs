use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Widget, sized_box};
use crate::View;

/// Espacio vacío flexible: ocupa una parte del espacio
/// restante del eje principal del padre según su `flex`
/// (1 por defecto). En un eje sin espacio definido (p. ej.
/// dentro de un scroll vertical) mide cero en ese eje.
pub struct Spacer {
    modifiers: ViewModifiers,
}

impl Default for Spacer {
    fn default() -> Self {
        Self::new()
    }
}

impl Spacer {
    pub fn new() -> Self {
        Self {
            modifiers: ViewModifiers::with_flex(1),
        }
    }

    box_modifiers!();

    pub fn build(self) -> View {
        self.modifiers.apply(sized_box(None, None, None))
    }
}

impl Widget for Spacer {
    fn build(self) -> View {
        Spacer::build(self)
    }
}

/// Hijo que absorbe espacio restante del eje principal del
/// padre según su `flex` (1 por defecto). Es el builder de
/// `expanded(child)` / `child.flex(w)`: en este motor `flex`
/// solo crece dentro del espacio extra; no hay una variante
/// «shrink-wrap» distinta por implementar.
pub struct Expanded {
    child: View,
    modifiers: ViewModifiers,
}

impl Expanded {
    pub fn new(child: impl Widget) -> Self {
        Self {
            child: child.build(),
            modifiers: ViewModifiers::with_flex(1),
        }
    }

    box_modifiers!();

    pub fn build(self) -> View {
        self.modifiers.apply(self.child)
    }
}

impl Widget for Expanded {
    fn build(self) -> View {
        Expanded::build(self)
    }
}
