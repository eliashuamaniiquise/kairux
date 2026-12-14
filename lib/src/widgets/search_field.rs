//! SearchField (M07.3): a single-line `TextField` with a
//! leading search icon and a trailing clear action, composed
//! from the existing primitives. Filtering logic stays
//! application-owned: the field only reports its text
//! through the usual `TextFieldState` (readable via
//! `Runtime::widget_state`) and never schedules work.

use super::style::ComponentStyle;
use super::state::{BuildContext, StateStore};
use super::{
    Icon, IconButton, IconGlyph, TextField, TextFieldState, Widget, WidgetKey,
    sanitize_for_mode,
};
use crate::{ButtonId, View};

/// Search input: leading `Search` icon, trailing clear
/// `IconButton` (visible only while the text is non-empty
/// and the field is enabled). The clear action empties the
/// shared `TextFieldState` through the standard
/// `bind_button` state handler; its `ButtonId` routes like
/// any other button for applications that also want to
/// react to the click.
pub struct SearchField {
    key: WidgetKey,
    button_id: ButtonId,
    clear_button_id: ButtonId,
    initial: String,
    placeholder: Option<String>,
    enabled: bool,
    semantics_label: Option<String>,
    label_text: Option<String>,
    supporting_text: Option<String>,
    error_controlled: bool,
    error_value: Option<String>,
    required: bool,
    theme_override: Option<crate::MaterialTheme>,
    control_style: ComponentStyle,
}

impl SearchField {
    pub fn new(key: WidgetKey, button_id: ButtonId, clear_button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            clear_button_id,
            initial: String::new(),
            placeholder: None,
            enabled: true,
            semantics_label: None,
            label_text: None,
            supporting_text: None,
            error_controlled: false,
            error_value: None,
            required: false,
            theme_override: None,
            control_style: ComponentStyle::new(),
        }
    }

    pub fn initial(mut self, text: impl Into<String>) -> Self {
        self.initial = text.into();
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn semantics_label(mut self, label: impl Into<String>) -> Self {
        self.semantics_label = Some(label.into());
        self
    }

    pub fn label_text(mut self, label: impl Into<String>) -> Self {
        self.label_text = Some(label.into());
        self
    }

    pub fn supporting_text(mut self, text: impl Into<String>) -> Self {
        self.supporting_text = Some(text.into());
        self
    }

    /// Controlled error passthrough (see `TextField::error`).
    pub fn error(mut self, error: Option<String>) -> Self {
        self.error_controlled = true;
        self.error_value = error;
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    pub fn themed_with(mut self, theme: &crate::MaterialTheme) -> Self {
        self.theme_override = Some(theme.clone());
        self
    }

    pub fn control_style(mut self, style: ComponentStyle) -> Self {
        self.control_style = style;
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let initial = self.initial.clone();
        let enabled = self.enabled;
        // The inner TextField claims the shared editor
        // state when it builds; peek (never claim here) for
        // the clear button's visibility, falling back to
        // the sanitized initial text on the first build.
        let text = ctx
            .peek_state::<TextFieldState>(&key)
            .map(|state| state.controller().text().to_string())
            .unwrap_or_else(|| sanitize_for_mode(&initial, false));
        let theme = self
            .theme_override
            .clone()
            .unwrap_or_else(|| ctx.theme().clone());
        let tint = theme.colors.on_surface_variant;
        let mut field = TextField::new(key, self.button_id)
            .initial(initial)
            .enabled(enabled)
            .prefix(Icon::new(IconGlyph::Search).size(20.0).color(tint));
        if let Some(placeholder) = &self.placeholder {
            field = field.placeholder(placeholder.clone());
        }
        if let Some(label) = &self.semantics_label {
            field = field.semantics_label(label.clone());
        }
        if let Some(label) = &self.label_text {
            field = field.label_text(label.clone());
        }
        if let Some(supporting) = &self.supporting_text {
            field = field.supporting_text(supporting.clone());
        }
        if self.error_controlled {
            field = field.error(self.error_value.clone());
        }
        if self.required {
            field = field.required(true);
        }
        if let Some(theme) = &self.theme_override {
            field = field.themed_with(theme);
        }
        if !self.control_style.is_empty() {
            field = field.control_style(self.control_style.clone());
        }
        if enabled && !text.is_empty() {
            let clear = IconButton::new(self.clear_button_id, IconGlyph::Close, "Clear search")
                .size(20.0)
                .color(tint)
                .build(ctx);
            field = field.suffix(clear);
        }
        let view = field.build(ctx);
        // The clear binding registers after the inner field
        // claimed its state (bind_button requires a prior
        // claim in this pass); bindings are collected for
        // the whole pass, so order within it is free.
        if enabled {
            ctx.bind_button(
                self.clear_button_id,
                self.key.clone(),
                |state: &mut TextFieldState| {
                    let changed = state.clear_text();
                    if changed {
                        state.note_action("search cleared");
                    }
                    changed
                },
            );
        }
        view
    }
}

impl Widget for SearchField {
    fn build(self) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        SearchField::build(self, &mut ctx)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        SearchField::build(self, ctx)
    }
}
