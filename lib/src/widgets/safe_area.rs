//! `SafeArea`: keeps content clear of window insets
//! (Phase 07H.2).
//!
//! The frame receives the *unconsumed* window insets
//! (host-reported insets minus the area the host frame
//! already excludes, plus overlay-keyboard occlusion) and
//! threads them through measurement. Each `SafeArea`
//! pads every enabled side by the larger of the remaining
//! inset and the side's configured minimum, and consumes
//! the inset for its subtree: nested safe areas never
//! pad twice for the same system-bar area, while siblings
//! outside see the full remainder. On `adjustResize`
//! hosts the keyboard already shrank the frame and
//! reports zero occlusion, so the bottom side is not
//! reduced twice. Works identically in debug and release.

use super::modifiers::{ViewModifiers, box_modifiers};
use super::{BuildContext, CtxWidget, Widget};
use crate::{Content, EdgePadding, View};

/// Pads its child by the unconsumed window insets on the
/// enabled sides (all four by default), each at least its
/// configured minimum from `minimum(..)` (zero by default).
pub struct SafeArea {
    child: Option<View>,
    left: bool,
    top: bool,
    right: bool,
    bottom: bool,
    minimum: EdgePadding,
    modifiers: ViewModifiers,
}

impl Default for SafeArea {
    fn default() -> Self {
        Self::new(crate::column([]))
    }
}

impl SafeArea {
    pub fn new(child: impl Widget) -> Self {
        Self {
            child: Some(child.build()),
            left: true,
            top: true,
            right: true,
            bottom: true,
            minimum: EdgePadding::ZERO,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Sets a context-built (stateful) child, replacing
    /// the constructor child (Phase M01 single-child
    /// semantics).
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.child = Some(child.build_with_context(ctx));
        self
    }

    /// Enables or disables the top inset protection.
    pub fn top(mut self, enabled: bool) -> Self {
        self.top = enabled;
        self
    }

    /// Enables or disables the bottom inset protection.
    pub fn bottom(mut self, enabled: bool) -> Self {
        self.bottom = enabled;
        self
    }

    /// Enables or disables the left inset protection.
    pub fn left(mut self, enabled: bool) -> Self {
        self.left = enabled;
        self
    }

    /// Enables or disables the right inset protection.
    pub fn right(mut self, enabled: bool) -> Self {
        self.right = enabled;
        self
    }

    /// Enables or disables both vertical sides at once.
    pub fn vertical(mut self, enabled: bool) -> Self {
        self.top = enabled;
        self.bottom = enabled;
        self
    }

    /// Enables or disables both horizontal sides at once.
    pub fn horizontal(mut self, enabled: bool) -> Self {
        self.left = enabled;
        self.right = enabled;
        self
    }

    /// Per-side minimum padding (logical px) for the
    /// enabled sides: each enabled side pads by the
    /// larger of its remaining inset and this minimum.
    pub fn minimum(mut self, minimum: EdgePadding) -> Self {
        self.minimum = minimum;
        self
    }

    /// Same minimum on every side.
    pub fn minimum_all(mut self, pixels: usize) -> Self {
        self.minimum = EdgePadding::all(pixels);
        self
    }

    /// Minimums by axis: horizontal sides, vertical sides.
    pub fn minimum_symmetric(mut self, horizontal: usize, vertical: usize) -> Self {
        self.minimum = EdgePadding::symmetric(horizontal, vertical);
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        self.modifiers.apply(View::new(Content::SafeArea {
            child: Box::new(child),
            left: self.left,
            top: self.top,
            right: self.right,
            bottom: self.bottom,
            minimum: self.minimum,
        }))
    }
}

impl Widget for SafeArea {
    fn build(self) -> View {
        SafeArea::build(self)
    }
}
