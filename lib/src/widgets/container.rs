use super::modifiers::{ViewModifiers, box_modifiers};
use super::{BuildContext, CtxWidget, Widget, container};
use crate::View;

/// Contenedor declarativo de un solo hijo, con los modificadores
/// de `View` respaldados por el motor. Equivale a la función
/// `container` (columna estirada con un hijo) más modificadores.
pub struct Container {
    child: Option<View>,
    width: Option<crate::Length>,
    height: Option<crate::Length>,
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

    /// Desired outer width (Phase M03 `Length`; integer
    /// and float literals convert via `Into<Length>`).
    pub fn width(mut self, width: impl Into<crate::Length>) -> Self {
        self.width = Some(width.into());
        self
    }

    /// Desired outer height (see [`Container::width`]).
    pub fn height(mut self, height: impl Into<crate::Length>) -> Self {
        self.height = Some(height.into());
        self
    }

    /// Desired outer size (see [`Container::width`]).
    pub fn size(
        mut self,
        width: impl Into<crate::Length>,
        height: impl Into<crate::Length>,
    ) -> Self {
        self.width = Some(width.into());
        self.height = Some(height.into());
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
        let mut view = container(child);
        if let Some(width) = self.width {
            view = view.width(width);
        }
        if let Some(height) = self.height {
            view = view.height(height);
        }
        self.modifiers.apply(view)
    }
}

impl Widget for Container {
    fn build(self) -> View {
        Container::build(self)
    }
}
