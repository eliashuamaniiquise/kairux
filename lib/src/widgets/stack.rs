//! `Stack` and `Positioned` (Phase 07H.2): overlapping
//! children over the engine's overlay flow.
//!
//! The stack takes the size of its first (base) child;
//! later children paint and hit-test above it in order.
//! Base and unpositioned layers arrange over the full
//! stack rect like overlay wrappers do; a `Positioned`
//! child instead anchors at its configured edges with
//! its measured size (offsets are unsigned logical px,
//! so positioned children may overflow the far edges
//! but never bleed past the near ones — use
//! `OverflowPolicy::Allow` for intentional overflow).

use super::modifiers::{ViewModifiers, box_modifiers};
use super::{BuildContext, CtxWidget, Widget};
use crate::core::{Flow, StackPosition};
use crate::{Content, View};

/// Overlapping stack: first child is the base.
pub struct Stack {
    children: Vec<View>,
    modifiers: ViewModifiers,
}

impl Default for Stack {
    fn default() -> Self {
        Self::new()
    }
}

impl Stack {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            modifiers: ViewModifiers::default(),
        }
    }

    /// Adds a layer (widget, `View` or custom component).
    pub fn child(mut self, child: impl Widget) -> Self {
        self.children.push(child.build());
        self
    }

    /// Adds a collection of layers, preserving order.
    pub fn children<W: Widget>(mut self, children: impl IntoIterator<Item = W>) -> Self {
        self.children
            .extend(children.into_iter().map(Widget::build));
        self
    }

    /// Adds a context-built layer (Phase M01).
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.children.push(child.build_with_context(ctx));
        self
    }

    /// Adds a collection of context-built layers.
    pub fn children_ctx<W: CtxWidget>(
        mut self,
        ctx: &mut BuildContext,
        children: impl IntoIterator<Item = W>,
    ) -> Self {
        self.children
            .extend(children.into_iter().map(|c| c.build_with_context(ctx)));
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        self.modifiers
            .apply(View::new(Content::Stack(Flow::Overlay, self.children)))
    }
}

impl Widget for Stack {
    fn build(self) -> View {
        Stack::build(self)
    }
}

/// A stack layer anchored by its edges (logical px).
/// Unset edges fall back to the start of the stack rect;
/// `right`/`bottom` anchor from the far edge when the
/// opposite edge is unset.
pub struct Positioned {
    child: View,
    left: Option<usize>,
    top: Option<usize>,
    right: Option<usize>,
    bottom: Option<usize>,
}

impl Positioned {
    pub fn new(child: impl Widget) -> Self {
        Self {
            child: child.build(),
            left: None,
            top: None,
            right: None,
            bottom: None,
        }
    }

    /// Anchors a context-built (stateful) child (Phase M01).
    pub fn new_ctx(ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        Self {
            child: child.build_with_context(ctx),
            left: None,
            top: None,
            right: None,
            bottom: None,
        }
    }

    pub fn left(mut self, pixels: usize) -> Self {
        self.left = Some(pixels);
        self
    }

    pub fn top(mut self, pixels: usize) -> Self {
        self.top = Some(pixels);
        self
    }

    pub fn right(mut self, pixels: usize) -> Self {
        self.right = Some(pixels);
        self
    }

    pub fn bottom(mut self, pixels: usize) -> Self {
        self.bottom = Some(pixels);
        self
    }

    pub fn build(self) -> View {
        self.child.set_stack_position(StackPosition {
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
        })
    }
}

impl Widget for Positioned {
    fn build(self) -> View {
        Positioned::build(self)
    }
}
