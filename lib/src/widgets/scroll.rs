use super::modifiers::{ViewModifiers, box_modifiers};
use super::{BuildContext, CtxWidget, Widget};
use crate::{ScrollId, View};

/// Declarative vertical scroll region.
///
/// Identity is always explicit (`ScrollId` in the
/// constructor): no automatic ids are generated. Equivalent
/// to the `vertical_scroll` function plus modifiers; inside a
/// column it takes its height from `flex(1)` as before.
///
/// Vertical only — there is no horizontal scroll container
/// (use `Wrap`, clipping or `OverflowPolicy` horizontally).
/// Nested regions consume wheel/drag deltas innermost-first
/// with remainder chaining (GST-04): a partially consumed delta
/// flows to the next outer region. Dragging is arbitrated by
/// the runtime gesture arena (M05.1): vertical-dominant drags
/// scroll and cancel taps/captures; there is no inertia or
/// fling physics yet (M05.3).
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

    /// Sets the scrollable content; a second `child` replaces it.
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
        self.modifiers.apply(crate::vertical_scroll(self.id, child))
    }
}

impl Widget for VerticalScroll {
    fn build(self) -> View {
        VerticalScroll::build(self)
    }
}
