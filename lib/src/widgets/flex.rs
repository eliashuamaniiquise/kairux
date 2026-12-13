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

/// How a `Flexible` child uses its flex share (Phase 07H.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlexibleFit {
    /// The child grows to fill its share of the extra
    /// space (the historical `Expanded` behavior).
    #[default]
    Tight,
    /// The share reserves space among siblings, but the
    /// child keeps its measured size, start-aligned
    /// inside the share.
    Loose,
}

/// Flexible child with configurable weight and fit:
/// `Flexible::new(child).flex(2).loose()`. Equivalent to
/// `Expanded` with `.fit(fit)`; `Expanded` remains the
/// tight-fitting shorthand.
pub struct Flexible {
    child: View,
    fit: FlexibleFit,
    modifiers: ViewModifiers,
}

impl Flexible {
    pub fn new(child: impl Widget) -> Self {
        Self {
            child: child.build(),
            fit: FlexibleFit::Tight,
            modifiers: ViewModifiers::with_flex(1),
        }
    }

    /// Keeps the measured size inside the reserved share.
    pub fn loose(mut self) -> Self {
        self.fit = FlexibleFit::Loose;
        self
    }

    /// Grows to fill the share (the default).
    pub fn tight(mut self) -> Self {
        self.fit = FlexibleFit::Tight;
        self
    }

    pub fn fit(mut self, fit: FlexibleFit) -> Self {
        self.fit = fit;
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let view = self.modifiers.apply(self.child);
        match self.fit {
            FlexibleFit::Loose => view.set_flex_loose(true),
            FlexibleFit::Tight => view,
        }
    }
}

impl Widget for Flexible {
    fn build(self) -> View {
        Flexible::build(self)
    }
}
