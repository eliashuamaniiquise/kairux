use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::style::{
    CheckboxTemplate, ComponentStyle, ControlState, DefaultToggleTemplate, ResolvedStyle,
    ToggleParts, state_style,
};
use super::{Align, Button, SizedBox, Text, WidgetKey};
use crate::{ButtonId, Color, View};

const PRIMARY: Color = Color(30, 100, 220);
const OUTLINE: Color = Color(120, 120, 120);
const DISABLED: Color = Color(160, 160, 165);
const INK: Color = Color(40, 40, 40);

/// Casilla de verificación con estado local (`bool` en el
/// almacén del `Runtime`). El indicador es un cuadrado
/// redondeado con un núcleo relleno cuando está marcada
/// (geometría del motor, sin glifos de iconos). Deshabilitada:
/// sin botón ni binding, colores atenuados, el estado se conserva.
pub struct Checkbox {
    key: WidgetKey,
    button_id: ButtonId,
    label: String,
    initial: bool,
    enabled: bool,
    size: usize,
    themed: bool,
    theme_override: Option<crate::MaterialTheme>,
    control_style: ComponentStyle,
    state: ControlState,
    template: Option<Box<dyn CheckboxTemplate>>,
    modifiers: ViewModifiers,
}

impl Checkbox {
    pub fn new(key: WidgetKey, button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            label: String::new(),
            initial: false,
            enabled: true,
            size: 22,
            themed: false,
            theme_override: None,
            control_style: ComponentStyle::new(),
            state: ControlState::default(),
            template: None,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Valor inicial (solo la primera vez que aparece la clave).
    pub fn initial(mut self, initial: bool) -> Self {
        self.initial = initial;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Lado de la caja en píxeles lógicos.
    pub fn size(mut self, size: usize) -> Self {
        self.size = size.max(8);
        self
    }

    /// Resolves visual values from the theme in scope in
    /// the `BuildContext` (`ctx.theme()`), including
    /// subtree overrides. Without it, legacy fixed colors
    /// are kept.
    pub fn themed(mut self) -> Self {
        self.themed = true;
        self
    }

    /// Explicit theme override (API-20 precedence: this
    /// wins over the context/subtree theme; without it,
    /// `themed()` resolves from the `BuildContext` theme).
    pub fn themed_with(mut self, theme: &crate::MaterialTheme) -> Self {
        self.theme_override = Some(theme.clone());
        self
    }

    /// Component style layer (checked fill = background,
    /// mark/label color = content color, unchecked border
    /// = outline).
    pub fn control_style(mut self, style: ComponentStyle) -> Self {
        self.control_style = style;
        self
    }

    /// Caller-supplied visual state (focused/hovered/...).
    pub fn state(mut self, state: ControlState) -> Self {
        self.state = state;
        self
    }

    /// Visual structure template around indicator and label.
    /// The toggle binding stays in this widget.
    pub fn template(mut self, template: impl CheckboxTemplate + 'static) -> Self {
        self.template = Some(Box::new(template));
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let checked = *ctx.state::<bool>(&key, || self.initial);
        let semantics_label = self.label.clone();
        if self.enabled {
            ctx.bind_button(self.button_id, key.clone(), |state: &mut bool| {
                *state = !*state;
                true
            });
        }
        ctx.register_focus(&key, self.enabled, Some(self.button_id));
        ctx.set_cursor(
            self.button_id,
            if self.enabled {
                crate::runtime::CursorKind::Pointer
            } else {
                crate::runtime::CursorKind::NotAllowed
            },
        );
        // Style resolution (Phase 07B). Unstyled checkboxes
        // keep the legacy fixed palette pixel for pixel.
        let styled = self.themed || self.theme_override.is_some() || !self.control_style.is_empty();
        let theme = self
            .theme_override
            .clone()
            .unwrap_or_else(|| ctx.theme().clone());
        let mut state = self.state;
        state.enabled = self.enabled;
        // Automatic interaction state (Phase 07G): focus,
        // hover and press come from the Runtime snapshot.
        state.focused |= self.enabled && ctx.is_focused(&key);
        state.hovered |= self.enabled && ctx.is_hovered(self.button_id);
        state.pressed |= self.enabled && ctx.is_pressed(self.button_id);
        let legacy = ComponentStyle::new()
            .background(PRIMARY)
            .content_color(Color(255, 255, 255))
            .outline(OUTLINE);
        let token_layer = if styled {
            ComponentStyle::new()
                .background(theme.colors.primary)
                .typography(theme.typography.body)
                .outline(theme.colors.on_surface_variant)
        } else {
            ComponentStyle::new()
        };
        let state_layer = if styled {
            state_style(&theme, &state)
        } else {
            ComponentStyle::new()
        };
        // The box modifiers keep applying to the whole row
        // at the end (legacy behavior); they intentionally
        // do not recolor the indicator itself.
        let resolved: ResolvedStyle =
            ResolvedStyle::resolve(&[legacy, token_layer, self.control_style, state_layer]);
        let checked_fill = resolved
            .background_color()
            .map(|c| c.rgb())
            .unwrap_or(PRIMARY);
        let mark_color = if styled {
            resolved
                .foreground_color()
                .map(|c| c.rgb())
                .unwrap_or(Color(255, 255, 255))
        } else {
            Color(255, 255, 255)
        };
        let (fill, outline) = if !self.enabled {
            let disabled = if styled {
                resolved
                    .outline_color()
                    .map(|c| c.rgb())
                    .unwrap_or(DISABLED)
            } else {
                DISABLED
            };
            (disabled, disabled)
        } else if checked {
            (checked_fill, checked_fill)
        } else {
            (
                Color(0, 0, 0),
                if styled {
                    resolved.outline_color().map(|c| c.rgb()).unwrap_or(OUTLINE)
                } else {
                    OUTLINE
                },
            )
        };
        let mut indicator = SizedBox::new()
            .size(self.size, self.size)
            .rounded((self.size / 5).max(2))
            .outline(outline);
        if checked {
            let inner = self.size / 2;
            indicator = indicator.child(Align::center(
                SizedBox::new()
                    .size(inner, inner)
                    .rounded(2)
                    .background(mark_color),
            ));
        }
        if checked {
            indicator = indicator.background(fill);
        }

        let label_view = if self.label.is_empty() {
            None
        } else {
            let color = if !self.enabled {
                if styled {
                    resolved
                        .foreground_color()
                        .map(|c| c.rgb())
                        .unwrap_or(theme.colors.on_surface_variant)
                } else {
                    DISABLED
                }
            } else if styled {
                theme.colors.on_surface
            } else {
                INK
            };
            let mut text = Text::new(self.label)
                .style(resolved.text_style().unwrap_or_default())
                .color(color);
            if styled {
                text = text.font_family(theme.typography.family.clone());
            }
            Some(text.build())
        };
        let parts = ToggleParts {
            indicator: indicator.build(),
            label: label_view,
        };
        let row = match self.template {
            Some(template) => template.render(parts, &resolved),
            None => DefaultToggleTemplate.render(parts, &resolved),
        };
        let view = if self.enabled {
            let mut button = Button::new("").id(self.button_id).child(row);
            if styled {
                button = button.clear_default_background();
            }
            button.build()
        } else {
            row
        };
        let view = view.semantics(
            crate::widgets::SemanticsDesc::new(crate::widgets::AccessibilityRole::Checkbox)
                .label_opt(semantics_label)
                .value(crate::widgets::SemanticsValue::Bool(checked))
                .checked(checked)
                .enabled(self.enabled)
                .widget_key(key.clone())
                .actions(if self.enabled {
                    crate::widgets::SemanticsActions::ACTIVATE
                        .union(crate::widgets::SemanticsActions::TOGGLE)
                        .union(crate::widgets::SemanticsActions::FOCUS)
                } else {
                    crate::widgets::SemanticsActions::none()
                }),
        );
        self.modifiers.apply(view)
    }
}

impl StatefulWidget for Checkbox {
    type State = bool;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> bool {
        self.initial
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        Checkbox::build(self, ctx)
    }
}
