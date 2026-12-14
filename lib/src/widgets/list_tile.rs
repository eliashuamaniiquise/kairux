use super::modifiers::{ViewModifiers, box_modifiers};
use super::style::{
    ComponentStyle, ControlState, DefaultListTileTemplate, ListTileParts, ListTileTemplate,
    ResolvedStyle, state_style,
};
use super::{Button, Widget};
use crate::material::MaterialTheme;
use crate::BuildContext;
use crate::{ButtonId, View};

/// Reusable list row: optional `leading`, a `title`/`subtitle`
/// column (either may be absent) and optional `trailing`.
/// No fixed dimensions: it sizes to its content and the
/// available width (the title expands with flex).
///
/// With `.id(ButtonId)` the whole row is a button of the
/// existing system (click -> `Application::on_click`); without
/// an id it is inert. Default padding: 8 logical.
///
/// Phase 07B: `themed(theme)` adds the token layer (small
/// radius, standard padding from the spacing scale),
/// `control_style(..)`/`state(..)` add their layers, direct
/// modifiers stay explicit, `enabled(false)` renders the
/// same structure inert with the disabled state style, and
/// `template(..)` swaps the slot arrangement.
pub struct ListTile {
    leading: Option<View>,
    title: Option<View>,
    subtitle: Option<View>,
    trailing: Option<View>,
    id: Option<ButtonId>,
    spacing: usize,
    theme: Option<MaterialTheme>,
    control_style: ComponentStyle,
    state: ControlState,
    template: Option<Box<dyn ListTileTemplate>>,
    modifiers: ViewModifiers,
}

impl Default for ListTile {
    fn default() -> Self {
        Self::new()
    }
}

impl ListTile {
    pub fn new() -> Self {
        Self {
            leading: None,
            title: None,
            subtitle: None,
            trailing: None,
            id: None,
            spacing: 12,
            theme: None,
            control_style: ComponentStyle::new(),
            state: ControlState::default(),
            template: None,
            modifiers: ViewModifiers::with_surface(None::<crate::ColorA>, 8, 0),
        }
    }

    pub fn leading(mut self, leading: impl Widget) -> Self {
        self.leading = Some(leading.build());
        self
    }

    pub fn title(mut self, title: impl Widget) -> Self {
        self.title = Some(title.build());
        self
    }

    pub fn subtitle(mut self, subtitle: impl Widget) -> Self {
        self.subtitle = Some(subtitle.build());
        self
    }

    pub fn trailing(mut self, trailing: impl Widget) -> Self {
        self.trailing = Some(trailing.build());
        self
    }

    /// Gap between slots (leading/text column/trailing).
    pub fn spacing(mut self, spacing: usize) -> Self {
        self.spacing = spacing;
        self
    }

    /// Interactive identity: the whole row acts as a button.
    pub fn id(mut self, id: ButtonId) -> Self {
        self.id = Some(id);
        self
    }

    /// Resolves the token layer from `theme`.
    pub fn themed(mut self, theme: &MaterialTheme) -> Self {
        self.theme = Some(theme.clone());
        self
    }

    /// Component style layer.
    pub fn control_style(mut self, style: ComponentStyle) -> Self {
        self.control_style = style;
        self
    }

    /// Visual state snapshot.
    pub fn state(mut self, state: ControlState) -> Self {
        self.state = state;
        self
    }

    /// Convenience for `state.enabled`: a disabled tile is
    /// inert even when it has an `id`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.state.enabled = enabled;
        self
    }

    /// Visual structure template over the four slots.
    pub fn template(mut self, template: impl ListTileTemplate + 'static) -> Self {
        self.template = Some(Box::new(template));
        self
    }

    box_modifiers!();

    pub fn build_with_context(mut self, ctx: &BuildContext) -> View {
        // API-20: explicit `themed(theme)` wins; otherwise a
        // control-styled tile resolves from the context
        // theme (subtree override or application root).
        if self.theme.is_none()
            && (!self.control_style.is_empty()
                || self.state != ControlState::default())
        {
            self.theme = Some(ctx.theme().clone());
        }
        self.build()
    }

    pub fn build(self) -> View {
        let explicit = self.modifiers.explicit_style();
        let resolved: ResolvedStyle = match &self.theme {
            Some(theme) => {
                let token_layer = ComponentStyle::new()
                    .padding(theme.tokens.spacing.sm.round() as usize)
                    .radius(crate::widgets::logical_px(theme.tokens.shape.small));
                ResolvedStyle::resolve(&[
                    ComponentStyle::new(),
                    token_layer,
                    self.control_style,
                    state_style(theme, &self.state),
                    explicit,
                ])
            }
            None => ResolvedStyle::resolve(&[ComponentStyle::new(), self.control_style, explicit]),
        };
        let parts = ListTileParts {
            leading: self.leading,
            title: self.title,
            subtitle: self.subtitle,
            trailing: self.trailing,
            spacing: self.spacing,
        };
        let inner = match self.template {
            Some(template) => template.render(parts, &resolved),
            None => DefaultListTileTemplate.render(parts, &resolved),
        };
        let mut modifiers = self.modifiers;
        modifiers.apply_style(&resolved);
        let clickable_id = self.id;
        let view = match (self.id, self.state.enabled) {
            (Some(id), true) => {
                // The inner button must not leak the legacy
                // mint default when this tile is styled: it
                // either paints the resolved background or
                // stays transparent.
                let mut button = Button::new("").id(id).child(inner);
                if let Some(color) = resolved.background_color() {
                    button = button.background(color);
                } else if self.theme.is_some()
                    || !self.control_style.is_empty()
                    || self.state != ControlState::default()
                {
                    button = button.clear_default_background();
                }
                modifiers.apply(button.build())
            }
            _ => {
                let surface = super::container(inner);
                modifiers.apply(surface)
            }
        };
        // Semantics (Phase 07G): clickable tiles are list
        // items; the internal button stays unlabelled.
        match clickable_id {
            Some(_) if self.state.enabled => {
                let mut desc =
                    crate::widgets::SemanticsDesc::new(crate::widgets::AccessibilityRole::ListItem)
                        .enabled(self.state.enabled)
                        .actions(
                            crate::widgets::SemanticsActions::ACTIVATE
                                .union(crate::widgets::SemanticsActions::FOCUS),
                        );
                if self.state.selected {
                    desc = desc.selected(true);
                }
                view.semantics(desc)
            }
            _ => view,
        }
    }
}

impl Widget for ListTile {
    fn build(self) -> View {
        ListTile::build(self)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        ListTile::build_with_context(self, ctx)
    }
}
