use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Text, Widget, container};
use crate::{Color, TextStyle, View};

/// Non-interactive compact label (see also `SelectableChip`).
/// Light gray background, padding 6, and radius 12 by
/// default; everything is overridable with the modifiers.
/// The default content is the text label; `.child(w)`
/// replaces it.
pub struct Chip {
    label: String,
    label_style: TextStyle,
    label_color: Color,
    custom: Option<View>,
    modifiers: ViewModifiers,
}

impl Chip {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            label_style: TextStyle::new(12.0),
            label_color: Color(40, 40, 40),
            custom: None,
            modifiers: ViewModifiers::with_surface(Some(Color(224, 224, 228)), 6, 12),
        }
    }

    /// Custom content; replaces the label.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.custom = Some(child.build());
        self
    }

    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.label_style = style;
        self
    }

    pub fn text_color(mut self, color: Color) -> Self {
        self.label_color = color;
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let content = match self.custom {
            Some(view) => view,
            None => Text::new(self.label)
                .style(self.label_style)
                .color(self.label_color)
                .build(),
        };
        self.modifiers.apply(container(content))
    }
}

impl Widget for Chip {
    fn build(self) -> View {
        Chip::build(self)
    }
}

// --- Selectable chip (Phase 8.5) ---

use super::state::{BuildContext, StatefulWidget};
use super::{Button, WidgetKey};
use crate::ButtonId;

/// Selectable chip with local state (`bool` by key).
/// Independent of the decorative `Chip`: this one does have
/// a binding (unless disabled) and selected/unselected styles.
pub struct SelectableChip {
    key: WidgetKey,
    button_id: ButtonId,
    label: String,
    custom: Option<View>,
    initial: bool,
    enabled: bool,
    selected_background: Color,
    selected_text_color: Color,
    label_color: Color,
    modifiers: ViewModifiers,
}

impl SelectableChip {
    pub fn new(key: WidgetKey, button_id: ButtonId, label: impl Into<String>) -> Self {
        Self {
            key,
            button_id,
            label: label.into(),
            custom: None,
            initial: false,
            enabled: true,
            selected_background: Color(30, 100, 220),
            selected_text_color: Color(255, 255, 255),
            label_color: Color(40, 40, 40),
            modifiers: ViewModifiers::with_surface(Some(Color(224, 224, 228)), 6, 12),
        }
    }

    pub fn child(mut self, child: impl Widget) -> Self {
        self.custom = Some(child.build());
        self
    }

    pub fn initial(mut self, initial: bool) -> Self {
        self.initial = initial;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn selected_background(mut self, color: Color) -> Self {
        self.selected_background = color;
        self
    }

    pub fn selected_text_color(mut self, color: Color) -> Self {
        self.selected_text_color = color;
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let selected = *ctx.state::<bool>(&key, || self.initial);
        if self.enabled {
            ctx.bind_button(self.button_id, key, |state: &mut bool| {
                *state = !*state;
                true
            });
        }
        let content = match self.custom {
            Some(view) => view,
            None => Text::new(self.label)
                .style(crate::TextStyle::new(12.0))
                .color(if selected && self.enabled {
                    self.selected_text_color
                } else if self.enabled {
                    self.label_color
                } else {
                    Color(150, 150, 155)
                })
                .build(),
        };
        let mut view = self.modifiers.apply(container(content));
        if !self.enabled {
            view = view.background(Color(205, 205, 210));
        } else if selected {
            view = view.background(self.selected_background);
        }
        if self.enabled {
            Button::new("").id(self.button_id).child(view).build()
        } else {
            view
        }
    }
}

impl StatefulWidget for SelectableChip {
    type State = bool;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> bool {
        self.initial
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        SelectableChip::build(self, ctx)
    }
}
