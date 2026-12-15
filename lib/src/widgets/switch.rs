use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::style::{
    ComponentStyle, ControlState, DefaultToggleTemplate, ResolvedStyle, SwitchTemplate,
    ToggleParts, state_style,
};
use super::{Align, Button, SizedBox, Text, WidgetKey};
use crate::{ButtonId, Color, HorizontalAlignment, VerticalAlignment, View};

const PRIMARY: Color = Color(30, 100, 220);
const TRACK_OFF: Color = Color(200, 200, 205);
const DISABLED: Color = Color(170, 170, 175);
const INK: Color = Color(40, 40, 40);

/// Interruptor booleano con estado local. La pista es una
/// píldora y el thumb un círculo alineado a izquierda
/// (apagado) o derecha (encendido) según el valor real; sin
/// animación de desplazamiento (sin ticks permanentes).
pub struct Switch {
    key: WidgetKey,
    button_id: ButtonId,
    label: String,
    initial: bool,
    enabled: bool,
    themed: bool,
    theme_override: Option<crate::MaterialTheme>,
    control_style: ComponentStyle,
    state: ControlState,
    template: Option<Box<dyn SwitchTemplate>>,
    modifiers: ViewModifiers,
}

impl Switch {
    pub fn new(key: WidgetKey, button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            label: String::new(),
            initial: false,
            enabled: true,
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

    pub fn initial(mut self, initial: bool) -> Self {
        self.initial = initial;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Resolves visual values from the theme in scope in
    /// the `BuildContext`. Without it, legacy fixed colors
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

    /// Component style layer (on track = background,
    /// thumb/label color = content color).
    pub fn control_style(mut self, style: ComponentStyle) -> Self {
        self.control_style = style;
        self
    }

    /// Caller-supplied visual state.
    pub fn state(mut self, state: ControlState) -> Self {
        self.state = state;
        self
    }

    /// Visual structure template around track and label.
    /// The toggle binding stays in this widget.
    pub fn template(mut self, template: impl SwitchTemplate + 'static) -> Self {
        self.template = Some(Box::new(template));
        self
    }

    box_modifiers!();

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let on = *ctx.state::<bool>(&key, || self.initial);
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
        // Style resolution (Phase 07B); unstyled switches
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
            .content_color(Color(255, 255, 255));
        let token_layer = if styled {
            ComponentStyle::new()
                .background(theme.colors.primary)
                .typography(theme.typography.body)
        } else {
            ComponentStyle::new()
        };
        let state_layer = if styled {
            state_style(&theme, &state)
        } else {
            ComponentStyle::new()
        };
        let resolved: ResolvedStyle =
            ResolvedStyle::resolve(&[legacy, token_layer, self.control_style, state_layer]);
        let on_track = resolved
            .background_color()
            .map(|c| c.rgb())
            .unwrap_or(PRIMARY);
        let on_thumb = if styled {
            resolved
                .foreground_color()
                .map(|c| c.rgb())
                .unwrap_or(Color(255, 255, 255))
        } else {
            Color(255, 255, 255)
        };
        let (track, thumb_color) = if !self.enabled {
            (DISABLED, Color(230, 230, 235))
        } else if on {
            (on_track, on_thumb)
        } else {
            (TRACK_OFF, Color(255, 255, 255))
        };
        let thumb = SizedBox::new()
            .size(20, 20)
            .rounded(10)
            .background(thumb_color);
        let track_view = SizedBox::new()
            .size(52, 28)
            .rounded(14)
            .background(track)
            .child(
                Align::new(thumb)
                    .horizontal(if on {
                        HorizontalAlignment::End
                    } else {
                        HorizontalAlignment::Start
                    })
                    .vertical(VerticalAlignment::Center),
            )
            .build();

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
            indicator: track_view,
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
            crate::widgets::SemanticsDesc::new(crate::widgets::AccessibilityRole::Switch)
                .label_opt(semantics_label)
                .value(crate::widgets::SemanticsValue::Bool(on))
                .checked(on)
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

impl StatefulWidget for Switch {
    type State = bool;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> bool {
        self.initial
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        Switch::build(self, ctx)
    }
}
