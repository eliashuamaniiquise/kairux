//! Real consumer of local state: independent counter per
//! instance (Phase 8.2).
//!
//! Each `CounterWidget` owns its identity ([`WidgetKey`]) and
//! the `ButtonId` of its button. Its counter lives in the
//! `Runtime` store — not in the application — and changes
//! only through clicks on its own button, explicitly
//! registered with `BuildContext::bind_button` during
//! construction. Changing properties (`label`) does not
//! reinitialize the state; reordering instances keeps each
//! counter with its key.

use super::state::{BuildContext, StatefulWidget};
use super::{Button, Column, Text, WidgetKey};
use crate::{ButtonId, View};

/// Local state of a `CounterWidget`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CounterState {
    count: u32,
}

impl CounterState {
    pub fn new() -> Self {
        Self { count: 0 }
    }

    pub fn count(&self) -> u32 {
        self.count
    }
}

/// Counter with local state: text with the count and its
/// own "Incrementar" button. Requires the `Runtime` build
/// context (`Application::build_with_context`); building it
/// with an arbitrary ephemeral context always shows it at zero.
pub struct CounterWidget {
    key: WidgetKey,
    button_id: ButtonId,
    label: String,
}

impl CounterWidget {
    pub fn new(key: WidgetKey, button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            label: "Clics".to_string(),
        }
    }

    /// Prefix of the count text (a property, not state:
    /// changing it between rebuilds reinitializes nothing).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let count = ctx.state::<CounterState>(&key, CounterState::new).count();
        ctx.bind_button(self.button_id, key, |state: &mut CounterState| {
            state.count = state.count.saturating_add(1);
            true
        });
        Column::new()
            .child(Text::new(format!("{}: {count}", self.label)))
            .child(Button::new("Incrementar").id(self.button_id))
            .build()
    }
}

impl StatefulWidget for CounterWidget {
    type State = CounterState;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> CounterState {
        CounterState::new()
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        CounterWidget::build(self, ctx)
    }
}
