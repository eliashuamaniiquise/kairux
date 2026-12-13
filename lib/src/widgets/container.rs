use super::modifiers::{ViewModifiers, box_modifiers};
use super::{BuildContext, CtxWidget, Widget, container};
use crate::View;

/// Contenedor declarativo de un solo hijo, con los modificadores
/// de `View` respaldados por el motor. Equivale a la función
/// `container` (columna estirada con un hijo) más modificadores.
pub struct Container {
    child: Option<View>,
    width: Option<usize>,
    height: Option<usize>,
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
            width: None,
            height: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Exact outer width in logical px (Phase 07H.2,
    /// parity with `SizedBox::width`).
    pub fn width(mut self, width: usize) -> Self {
        self.width = Some(width);
        self
    }

    /// Exact outer height in logical px (Phase 07H.2,
    /// parity with `SizedBox::height`).
    pub fn height(mut self, height: usize) -> Self {
        self.height = Some(height);
        self
    }

    /// Exact outer size in logical px.
    pub fn size(mut self, width: usize, height: usize) -> Self {
        self.width = Some(width);
        self.height = Some(height);
        self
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
        let view = container(child);
        let view = if self.width.is_some() || self.height.is_some() {
            view.constrained(crate::BoxConstraints::new(
                self.width.unwrap_or(0),
                self.width,
                self.height.unwrap_or(0),
                self.height,
            ))
        } else {
            view
        };
        self.modifiers.apply(view)
    }
}

impl Widget for Container {
    fn build(self) -> View {
        Container::build(self)
    }
}
