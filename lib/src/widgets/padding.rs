use super::modifiers::{ViewModifiers, box_modifiers};
use super::{BuildContext, CtxWidget, Widget};
use crate::View;

/// Rellena su hijo con un inset uniforme en píxeles lógicos.
/// Equivale a `child.build().padding(pixels)` más modificadores
/// (un `.padding()` de modificador, si se usa, gana por último).
pub struct Padding {
    pixels: usize,
    child: Option<View>,
    modifiers: ViewModifiers,
}

impl Padding {
    pub fn new(pixels: usize) -> Self {
        Self {
            pixels,
            child: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Fija el hijo; un segundo `child` lo sustituye.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    /// Sets a context-built (stateful) child, replacing
    /// any previous one (Phase M01 single-child semantics).
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.child = Some(child.build_with_context(ctx));
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        self.modifiers.apply(child.padding(self.pixels))
    }
}

impl Widget for Padding {
    fn build(self) -> View {
        Padding::build(self)
    }
}
