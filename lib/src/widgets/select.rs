//! Select (M07.3): a field button plus a popup option panel
//! composed through the existing overlay host (`OverlayView`
//! with `OverlayKind::PopupMenu`): placement clamps inside
//! the viewport, the modal barrier dismisses, and
//! Back/Escape close through `bind_back`. No second popup
//! manager. Option buttons own sequential ids starting at
//! `first_option_button_id` (the caller reserves the range,
//! as with `RadioGroup`); clicking an option activates its
//! id through the normal dispatch, so applications receive
//! selection events at `Application::on_click` and can read
//! the result from `SelectState`.
//!
//! Placement note: overlay children paint and hit-test
//! inside the host node bounds, so while open the select
//! reserves the panel height in its own layout (the panel
//! floats over that reserved area, siblings below shift
//! down). The barrier therefore covers the select rect:
//! taps inside it (outside the panel) dismiss; taps on
//! siblings below interact normally and leave the panel
//! open until toggle, Back/Escape or a pick closes it.

use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::style::{ComponentVariant, ControlState, DANGER_BACKGROUND};
use super::{
    Button, Column, Expanded, Icon, IconGlyph, OverlayKind, OverlayView, Row, SizedBox, Surface,
    SurfaceTone, Text, VerticalScroll, Widget, WidgetKey, overlay_host,
};
use crate::runtime::{KeyChord, KeyCode};
use crate::{ButtonId, ScrollId, View};

/// Maximum option rows shown before the panel scrolls
/// internally.
const MAX_VISIBLE_OPTIONS: usize = 6;
/// Approximate option row height in logical px (panel cap
/// and reserved-height estimate; buttons measure taller
/// than 42 with touch-target minimums, so the reserve adds
/// slack on top of this estimate).
const OPTION_ROW_PX: usize = 48;

/// One selectable option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption<V> {
    pub value: V,
    pub label: String,
    pub enabled: bool,
}

impl<V> SelectOption<V> {
    pub fn new(value: V, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Local state of a `Select`: the uncontrolled selection,
/// popup openness and keyboard highlight.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectState<V> {
    selected: Option<V>,
    open: bool,
    highlighted: Option<usize>,
}

impl<V> SelectState<V> {
    pub fn selected(&self) -> Option<&V> {
        self.selected.as_ref()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn highlighted(&self) -> Option<usize> {
        self.highlighted
    }
}

/// Dropdown select. Uncontrolled by default (selection in
/// `SelectState`); `value(..)` makes it controlled (the
/// widget argument always wins for display, clicks still
/// record the internal state and activate the option id so
/// the application can update its own value).
pub struct Select<V> {
    key: WidgetKey,
    button_id: ButtonId,
    first_option_button_id: ButtonId,
    barrier_button_id: ButtonId,
    scroll_id: ScrollId,
    options: Vec<SelectOption<V>>,
    initial: Option<V>,
    controlled_value: Option<Option<V>>,
    placeholder: String,
    label_text: Option<String>,
    supporting_text: Option<String>,
    error_value: Option<String>,
    required: bool,
    enabled: bool,
    semantics_label: Option<String>,
    theme_override: Option<crate::MaterialTheme>,
    modifiers: ViewModifiers,
}

impl<V> Select<V> {
    pub fn new(
        key: WidgetKey,
        button_id: ButtonId,
        first_option_button_id: ButtonId,
        barrier_button_id: ButtonId,
        scroll_id: ScrollId,
    ) -> Self {
        Self {
            key,
            button_id,
            first_option_button_id,
            barrier_button_id,
            scroll_id,
            options: Vec::new(),
            initial: None,
            controlled_value: None,
            placeholder: "Select".to_string(),
            label_text: None,
            supporting_text: None,
            error_value: None,
            required: false,
            enabled: true,
            semantics_label: None,
            theme_override: None,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn option(mut self, value: V, label: impl Into<String>) -> Self {
        self.options.push(SelectOption::new(value, label));
        self
    }

    pub fn options(mut self, options: Vec<SelectOption<V>>) -> Self {
        self.options = options;
        self
    }

    /// Initial uncontrolled selection (first build only).
    pub fn initial(mut self, value: V) -> Self {
        self.initial = Some(value);
        self
    }

    /// Controlled selection (always wins for display).
    pub fn value(mut self, value: V) -> Self {
        self.controlled_value = Some(Some(value));
        self
    }

    /// Controlled empty selection.
    pub fn clear_value(mut self) -> Self {
        self.controlled_value = Some(None);
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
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

    /// Controlled error text shown below the field
    /// (replaces supporting text). `None` clears it.
    pub fn error(mut self, error: Option<String>) -> Self {
        self.error_value = error;
        self
    }

    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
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

    pub fn themed_with(mut self, theme: &crate::MaterialTheme) -> Self {
        self.theme_override = Some(theme.clone());
        self
    }

    box_modifiers!();
}

impl<V: Clone + PartialEq + Send + 'static> Select<V> {
    fn first_enabled(options: &[SelectOption<V>]) -> Option<usize> {
        options.iter().position(|option| option.enabled)
    }

    fn selected_index(options: &[SelectOption<V>], selected: &Option<V>) -> Option<usize> {
        selected.as_ref().and_then(|value| {
            options
                .iter()
                .position(|option| option.enabled && option.value == *value)
        })
    }

    fn step_highlight(
        options: &[SelectOption<V>],
        current: Option<usize>,
        down: bool,
    ) -> Option<usize> {
        let enabled: Vec<usize> = options
            .iter()
            .enumerate()
            .filter(|(_, option)| option.enabled)
            .map(|(index, _)| index)
            .collect();
        if enabled.is_empty() {
            return None;
        }
        match current {
            None => Some(if down {
                enabled[0]
            } else {
                *enabled.last().expect("non-empty")
            }),
            Some(index) => {
                if down {
                    enabled
                        .iter()
                        .find(|&&candidate| candidate > index)
                        .copied()
                        .or(Some(index))
                } else {
                    enabled
                        .iter()
                        .rev()
                        .find(|&&candidate| candidate < index)
                        .copied()
                        .or(Some(index))
                }
            }
        }
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let initial = self.initial.clone();
        let options = self.options.clone();
        let theme = self
            .theme_override
            .clone()
            .unwrap_or_else(|| ctx.theme().clone());
        // Above/below-field texts sit on the page: they
        // resolve from the context theme, not the override.
        let page_theme = ctx.theme().clone();
        let enabled = self.enabled;

        let (selected, open, highlighted) = {
            let state = ctx.state::<SelectState<V>>(&key, || SelectState {
                selected: initial.clone(),
                open: false,
                highlighted: None,
            });
            (
                state.selected.clone(),
                state.open,
                state.highlighted,
            )
        };
        let shown_value = match &self.controlled_value {
            Some(controlled) => controlled.clone(),
            None => selected.clone(),
        };
        let shown_index = Self::selected_index(&options, &shown_value);
        let shown_label = shown_value.as_ref().and_then(|value| {
            options
                .iter()
                .find(|option| option.value == *value)
                .map(|option| option.label.clone())
        });

        ctx.register_focus(&key, enabled, Some(self.button_id));

        // Field toggle.
        if enabled {
            let values: Vec<V> = options.iter().map(|option| option.value.clone()).collect();
            let flags: Vec<bool> = options.iter().map(|option| option.enabled).collect();
            ctx.bind_button(self.button_id, key.clone(), move |state: &mut SelectState<V>| {
                state.open = !state.open;
                if state.open {
                    state.highlighted = state
                        .selected
                        .as_ref()
                        .and_then(|value| {
                            values
                                .iter()
                                .position(|candidate| candidate == value)
                        })
                        .filter(|index| flags.get(*index).copied().unwrap_or(false))
                        .or_else(|| flags.iter().position(|flag| *flag));
                }
                true
            });
            // Barrier dismissal and Back/Escape dismissal
            // (existing overlay contracts).
            ctx.bind_button(
                self.barrier_button_id,
                key.clone(),
                |state: &mut SelectState<V>| {
                    if state.open {
                        state.open = false;
                        true
                    } else {
                        false
                    }
                },
            );
            ctx.bind_back(key.clone(), |state: &mut SelectState<V>| {
                if state.open {
                    state.open = false;
                    true
                } else {
                    false
                }
            });
            // Keyboard: arrows open/move, Enter confirms.
            // When closed, Enter falls through to the field
            // button activation (toggle open).
            let down_options = options.clone();
            ctx.bind_focused_key(
                KeyChord::new(KeyCode::ArrowDown),
                key.clone(),
                move |state: &mut SelectState<V>| {
                    if !state.open {
                        state.open = true;
                        state.highlighted = Self::selected_index(
                            &down_options,
                            &state.selected.clone(),
                        )
                        .or_else(|| Self::first_enabled(&down_options));
                        return state.open;
                    }
                    let next =
                        Self::step_highlight(&down_options, state.highlighted, true);
                    let changed = next != state.highlighted;
                    state.highlighted = next;
                    changed
                },
            );
            let up_options = options.clone();
            ctx.bind_focused_key(
                KeyChord::new(KeyCode::ArrowUp),
                key.clone(),
                move |state: &mut SelectState<V>| {
                    if !state.open {
                        state.open = true;
                        state.highlighted = Self::selected_index(
                            &up_options,
                            &state.selected.clone(),
                        )
                        .or_else(|| Self::first_enabled(&up_options));
                        return state.open;
                    }
                    let next =
                        Self::step_highlight(&up_options, state.highlighted, false);
                    let changed = next != state.highlighted;
                    state.highlighted = next;
                    changed
                },
            );
            let enter_options = options.clone();
            ctx.bind_focused_key(
                KeyChord::new(KeyCode::Enter),
                key.clone(),
                move |state: &mut SelectState<V>| {
                    if !state.open {
                        return false;
                    }
                    let Some(index) = state.highlighted else {
                        return false;
                    };
                    let Some(option) = enter_options.get(index).filter(|o| o.enabled) else {
                        return false;
                    };
                    state.selected = Some(option.value.clone());
                    state.open = false;
                    state.highlighted = None;
                    true
                },
            );
        }

        // Option bindings + focus destinations while open.
        if open && enabled {
            for (index, option) in options.iter().enumerate() {
                if !option.enabled {
                    continue;
                }
                let option_id = ButtonId(self.first_option_button_id.0 + index as u64);
                let value = option.value.clone();
                ctx.bind_button(option_id, key.clone(), move |state: &mut SelectState<V>| {
                    state.selected = Some(value.clone());
                    state.open = false;
                    state.highlighted = None;
                    true
                });
                let option_key = WidgetKey::new(
                    key.scope().to_string(),
                    format!("{}:option:{index}", key.name()),
                );
                ctx.register_focus(&option_key, true, Some(option_id));
            }
        }

        // Field button.
        let caret = if open {
            IconGlyph::Collapse
        } else {
            IconGlyph::Expand
        };
        let field_text_color = if shown_label.is_some() {
            theme.colors.on_surface
        } else {
            theme.colors.on_surface_variant
        };
        let field_row = Row::new()
            .spacing(8)
            .cross_alignment(crate::CrossAxisAlignment::Center)
            .child(
                Expanded::new(
                    Text::new(shown_label.clone().unwrap_or_else(|| self.placeholder.clone()))
                        .color(field_text_color)
                        .build(),
                ),
            )
            .child(
                Icon::new(caret)
                    .size(18.0)
                    .color(theme.colors.on_surface_variant)
                    .build(),
            )
            .build();
        let field_state = ControlState {
            enabled,
            focused: ctx.is_focused(&key),
            selected: shown_value.is_some(),
            ..ControlState::default()
        };
        let field_view = Button::new("")
            .id(self.button_id)
            .child(field_row)
            .variant_with_theme(&theme, ComponentVariant::Secondary)
            .state(field_state)
            .enabled(enabled)
            .build_with_context(ctx);
        let value_text = shown_label.clone().unwrap_or_else(|| self.placeholder.clone());
        let mut desc = crate::widgets::SemanticsDesc::new(crate::widgets::AccessibilityRole::Button)
            .label(
                self.semantics_label
                    .clone()
                    .or_else(|| self.label_text.clone())
                    .unwrap_or_else(|| value_text.clone()),
            )
            .value(crate::widgets::SemanticsValue::Text(value_text))
            .enabled(enabled)
            .expanded(open)
            .actions(if enabled {
                crate::widgets::SemanticsActions::ACTIVATE
            } else {
                crate::widgets::SemanticsActions::none()
            })
            .widget_key(key.clone());
        if shown_value.is_some() {
            desc = desc.selected(true);
        }
        if let Some(error) = &self.error_value {
            desc = desc.description(error.clone());
        } else if let Some(supporting) = &self.supporting_text {
            desc = desc.description(supporting.clone());
        }
        let field_view = field_view.semantics(desc);

        let mut column = Column::new().spacing(4).stretch();
        if let Some(label) = &self.label_text {
            let label = if self.required {
                format!("{label} *")
            } else {
                label.clone()
            };
            column = column.child(
                Text::new(label)
                    .style(page_theme.typography.body)
                    .color(page_theme.colors.on_surface)
                    .build(),
            );
        }
        column = column.child(field_view);
        // Reserve the panel height in this node bounds
        // while open (see the module placement note): the
        // overlay panel floats over this blank area.
        if open && enabled {
            let rows = options.len().min(MAX_VISIBLE_OPTIONS);
            let reserve = rows * OPTION_ROW_PX + 16;
            column = column.child(SizedBox::new().height(reserve));
        }
        if let Some(error) = &self.error_value {
            column = column.child(
                Text::new(error.clone())
                    .style(theme.typography.body)
                    .color(DANGER_BACKGROUND)
                    .build(),
            );
        } else if let Some(supporting) = &self.supporting_text {
            column = column.child(
                Text::new(supporting.clone())
                    .style(page_theme.typography.body)
                    .color(page_theme.colors.on_surface_variant)
                    .build(),
            );
        }
        let base = self.modifiers.apply(column.build());

        if !open || !enabled {
            return base;
        }

        // Option panel (existing overlay placement).
        let mut list = Column::new().spacing(2);
        for (index, option) in options.iter().enumerate() {
            let option_id = ButtonId(self.first_option_button_id.0 + index as u64);
            let is_shown = shown_index == Some(index);
            let is_highlighted = highlighted == Some(index);
            let state = ControlState {
                enabled: option.enabled,
                selected: is_shown,
                focused: is_highlighted,
                ..ControlState::default()
            };
            let button = Button::new(option.label.clone())
                .id(option_id)
                .variant_with_theme(
                    &theme,
                    if is_shown || is_highlighted {
                        ComponentVariant::Secondary
                    } else {
                        ComponentVariant::Ghost
                    },
                )
                .state(state)
                .enabled(option.enabled)
                .build_with_context(ctx);
            list = list.child(button);
        }
        let list_view = list.build();
        let panel_inner = if options.len() > MAX_VISIBLE_OPTIONS {
            let scroll = VerticalScroll::new(self.scroll_id).child(list_view);
            super::SizedBox::new()
                .height(MAX_VISIBLE_OPTIONS * OPTION_ROW_PX)
                .child(scroll)
                .build()
        } else {
            list_view
        };
        let panel = Surface::new()
            .tone(SurfaceTone::Elevated)
            .padding(4)
            .elevation(2)
            .child(panel_inner)
            .build();
        let overlay = OverlayView::new(OverlayKind::PopupMenu, panel)
            .modal(true)
            .anchor(0.0, 0.0, 280.0, 44.0);
        overlay_host(base, &ctx.viewport(), vec![overlay], self.barrier_button_id)
    }
}

impl<V: Clone + PartialEq + Send + 'static> StatefulWidget for Select<V> {
    type State = SelectState<V>;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> SelectState<V> {
        SelectState {
            selected: self.initial.clone(),
            open: false,
            highlighted: None,
        }
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        Select::build(self, ctx)
    }
}

impl<V: Clone + PartialEq + Send + 'static> Widget for Select<V> {
    fn build(self) -> View {
        // Context builds are the norm; the pure build
        // resolves against light defaults through a
        // throwaway context (same pattern as IconButton).
        let mut store = super::state::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        Select::build(self, &mut ctx)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        Select::build(self, ctx)
    }
}
