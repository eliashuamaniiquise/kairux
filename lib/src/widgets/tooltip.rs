//! Hover tooltip (Phase 07G): shows its text under the
//! child after the anchor has been continuously hovered
//! for [`TOOLTIP_DELAY`]. The Runtime invalidates exactly
//! once when the delay elapses during a tick; leaving the
//! anchor hides it on the next rebuild (hover changes
//! invalidate already). Touch pointers never hover, so
//! tooltips never appear for touch-only interaction.

use std::time::Duration;

use super::state::BuildContext;
use super::{Column, Container, Text, Widget};
use crate::{ButtonId, View};

/// Continuous hover time before a tooltip appears.
pub const TOOLTIP_DELAY: Duration = Duration::from_millis(500);

/// Wraps a child and shows `text` below it while the
/// anchor button stays hovered past [`TOOLTIP_DELAY`].
pub struct Tooltip {
    anchor: ButtonId,
    text: String,
    child: Option<View>,
}

impl Tooltip {
    pub fn new(anchor: ButtonId, text: impl Into<String>) -> Self {
        Self {
            anchor,
            text: text.into(),
            child: None,
        }
    }

    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        ctx.register_tooltip_anchor(self.anchor);
        let child = self.child.unwrap_or_else(|| crate::column([]));
        let show = ctx.is_hovered(self.anchor) && ctx.hover_age() >= TOOLTIP_DELAY;
        if !show {
            return child;
        }
        let bubble = Container::new()
            .child(Text::new(self.text).build())
            .padding(8)
            .rounded(6)
            .background(crate::Color(40, 40, 48))
            .build();
        Column::new().spacing(4).child(child).child(bubble).build()
    }
}
