use super::modifiers::{ViewModifiers, box_modifiers};
use super::style::{CardTemplate, ComponentStyle, ControlState, ResolvedStyle};
use super::{BuildContext, ConstrainedBox, CtxWidget, Widget, container};
use crate::material::MaterialTheme;
use crate::{BoxConstraints, View};

/// Non-interactive card: a surface with optional
/// background/radius/elevation around a single child. It
/// never assigns button identity: for clickable cards
/// compose `Button` outside or use `ListTile::id` in rows.
/// No background by default (transparent).
///
/// Phase 07B: `themed(theme)` fills the token layer
/// (elevated background, large radius, card padding and
/// elevation from `DesignTokens`), `control_style(..)` and
/// `state(..)` add their layers, direct modifiers stay the
/// explicit layer, and `template(..)` swaps the visual
/// structure around the child without touching behavior.
pub struct Card {
    child: Option<View>,
    constraints: Option<BoxConstraints>,
    theme: Option<MaterialTheme>,
    control_style: ComponentStyle,
    state: ControlState,
    template: Option<Box<dyn CardTemplate>>,
    modifiers: ViewModifiers,
}

impl Default for Card {
    fn default() -> Self {
        Self::new()
    }
}

impl Card {
    pub fn new() -> Self {
        Self {
            child: None,
            constraints: None,
            theme: None,
            control_style: ComponentStyle::new(),
            state: ControlState::default(),
            template: None,
            modifiers: ViewModifiers::default(),
        }
    }

    /// Sets the child; a second `child` replaces the first.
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

    /// Bounds the total card size (after its content).
    pub fn constraints(mut self, constraints: BoxConstraints) -> Self {
        self.constraints = Some(constraints);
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

    /// Visual structure template around the child.
    pub fn template(mut self, template: impl CardTemplate + 'static) -> Self {
        self.template = Some(Box::new(template));
        self
    }

    box_modifiers!();

    pub fn build_with_context(mut self, ctx: &BuildContext) -> View {
        // API-20: explicit `themed(theme)` wins; otherwise a
        // control-styled card resolves from the context
        // theme (subtree override or application root).
        if self.theme.is_none() && !self.control_style.is_empty() {
            self.theme = Some(ctx.theme().clone());
        }
        self.build()
    }

    pub fn build(self) -> View {
        let explicit = self.modifiers.explicit_style();
        let resolved: ResolvedStyle = match &self.theme {
            Some(theme) => {
                let token_layer = ComponentStyle::new()
                    .background(theme.colors.elevated)
                    .radius(crate::widgets::logical_px(theme.tokens.shape.large))
                    .padding(crate::widgets::logical_px(
                        theme.tokens.component.card_padding,
                    ))
                    .elevation(theme.tokens.elevation.card);
                // Card token layer between defaults and the
                // component style; state/explicit on top
                // (cards have no built-in variant).
                ResolvedStyle::resolve(&[
                    ComponentStyle::new(),
                    token_layer,
                    self.control_style,
                    super::style::state_style(theme, &self.state),
                    explicit,
                ])
            }
            None => ResolvedStyle::resolve(&[ComponentStyle::new(), self.control_style, explicit]),
        };
        let inner = self.child.unwrap_or_else(|| crate::column([]));
        let inner = match self.constraints {
            Some(constraints) => ConstrainedBox::new(constraints).child(inner).build(),
            None => inner,
        };
        let composed = match self.template {
            Some(template) => template.render(inner, &resolved),
            None => container(inner),
        };
        let mut modifiers = self.modifiers;
        modifiers.apply_style(&resolved);
        modifiers.apply(composed)
    }
}

impl Widget for Card {
    fn build(self) -> View {
        Card::build(self)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        Card::build_with_context(self, ctx)
    }
}
