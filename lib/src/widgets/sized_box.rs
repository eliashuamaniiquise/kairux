use super::modifiers::{ViewModifiers, box_modifiers};
use super::{BuildContext, CtxWidget, Widget, sized_box};
use crate::View;

/// Box with optional explicit dimensions: the axis with
/// `None` uses the child's size. Equivalent to the
/// `sized_box` function plus modifiers.
pub struct SizedBox {
    width: Option<usize>,
    height: Option<usize>,
    child: Option<View>,
    modifiers: ViewModifiers,
}

impl Default for SizedBox {
    fn default() -> Self {
        Self::new()
    }
}

impl SizedBox {
    pub fn new() -> Self {
        Self {
            width: None,
            height: None,
            child: None,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn width(mut self, width: usize) -> Self {
        self.width = Some(width);
        self
    }

    pub fn height(mut self, height: usize) -> Self {
        self.height = Some(height);
        self
    }

    pub fn size(mut self, width: usize, height: usize) -> Self {
        self.width = Some(width);
        self.height = Some(height);
        self
    }

    /// Sets the child; a second `child` replaces it.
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
        self.modifiers
            .apply(sized_box(self.width, self.height, self.child))
    }
}

impl Widget for SizedBox {
    fn build(self) -> View {
        SizedBox::build(self)
    }
}
