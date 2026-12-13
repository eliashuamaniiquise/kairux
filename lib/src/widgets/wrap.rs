//! `Wrap`: a greedy wrapping row (Phase 07H.2).
//!
//! Children pack left-to-right into lines within the
//! available width; when the next child does not fit, a
//! new line starts below. `spacing`/`gap` separates
//! children and lines alike. A child wider than the
//! available width gets a line of its own and overflows
//! (see `OverflowPolicy`). In bounded contexts the
//! `Wrap` takes the full available width (block-like);
//! flex weights of children are ignored inside Wrap.

use super::modifiers::{ViewModifiers, stack_modifiers};
use super::{BuildContext, CtxWidget, Widget};
use crate::core::Flow;
use crate::{Content, View};

/// Wrapping row of heterogeneous children.
pub struct Wrap {
    children: Vec<View>,
    modifiers: ViewModifiers,
}

impl Default for Wrap {
    fn default() -> Self {
        Self::new()
    }
}

impl Wrap {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            modifiers: ViewModifiers::default(),
        }
    }

    /// Adds a child (widget, `View` or custom component).
    pub fn child(mut self, child: impl Widget) -> Self {
        self.children.push(child.build());
        self
    }

    /// Adds a collection of children, preserving order.
    pub fn children<W: Widget>(mut self, children: impl IntoIterator<Item = W>) -> Self {
        self.children
            .extend(children.into_iter().map(Widget::build));
        self
    }

    /// Adds a context-built child (Phase M01).
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.children.push(child.build_with_context(ctx));
        self
    }

    /// Adds a collection of context-built children.
    pub fn children_ctx<W: CtxWidget>(
        mut self,
        ctx: &mut BuildContext,
        children: impl IntoIterator<Item = W>,
    ) -> Self {
        self.children
            .extend(children.into_iter().map(|c| c.build_with_context(ctx)));
        self
    }

    stack_modifiers!();

    pub fn build(self) -> View {
        self.modifiers
            .apply(View::new(Content::Stack(Flow::Wrap, self.children)))
    }
}

impl Widget for Wrap {
    fn build(self) -> View {
        Wrap::build(self)
    }
}
