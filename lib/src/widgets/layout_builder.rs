//! `LayoutBuilder`: builds a subtree from its local
//! layout constraints (Phase 07H.2).
//!
//! Mechanism (two passes, no unsafe lifetimes): the
//! widget is built with context, so `build_with_context`
//! runs the closure with the constraints recorded for its
//! key during the previous measure pass — the exact
//! allotment its parent gave it (max bounds after
//! ancestor padding/constraints), *not* the global
//! viewport. The Runtime measures the applied tree,
//! records the local constraints of every claimed
//! builder key, and rebuilds once when they changed, so
//! the rendered frame already uses the corrected layout.
//! On the very first build (and in manual previews) the
//! closure receives viewport-derived fallback bounds
//! (`BuildContext::viewport_constraints`); `build()`
//! without a context receives unbounded constraints.
//!
//! Cost: apps using builders pay one extra build+measure
//! per rebuild while their allotments keep changing
//! (steady state: the constraints stop changing and no
//! extra pass runs). The closure runs once per build;
//! state claimed inside it is keyed as usual, so the
//! extra pass preserves widget state.

use std::sync::Arc;

use super::state::BuildContext;
use super::{Widget, WidgetKey};
use crate::{BoxConstraints, View};

/// Builds its child from the local `BoxConstraints` it
/// is allotted. Register under a stable `WidgetKey`
/// (like a scroll id): the key is how the Runtime hands
/// the measured allotment back on the next build.
pub struct LayoutBuilder {
    key: WidgetKey,
    builder: Arc<dyn Fn(BoxConstraints) -> View + Send + Sync>,
}

impl LayoutBuilder {
    pub fn new(
        key: WidgetKey,
        builder: impl Fn(BoxConstraints) -> View + Send + Sync + 'static,
    ) -> Self {
        Self {
            key,
            builder: Arc::new(builder),
        }
    }

    /// Builds with unbounded constraints (no Runtime
    /// measure pass). Prefer `build_with_context` inside
    /// `build_with_context` implementations.
    pub fn build(self) -> View {
        (self.builder)(BoxConstraints::unbounded()).set_layout_builder_key(self.key)
    }

    /// Builds with the local constraints recorded for
    /// this key in the previous measure pass (or the
    /// viewport-derived fallback on the first build).
    pub fn build_with_context(self, ctx: &mut BuildContext) -> View {
        ctx.register_layout_builder(self.key.clone());
        let constraints = ctx
            .layout_constraints(&self.key)
            .unwrap_or_else(|| ctx.viewport_constraints());
        (self.builder)(constraints).set_layout_builder_key(self.key)
    }
}

impl Widget for LayoutBuilder {
    fn build(self) -> View {
        LayoutBuilder::build(self)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        LayoutBuilder::build_with_context(self, ctx)
    }
}
