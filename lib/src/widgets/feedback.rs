//! Feedback components (M07.4): `EmptyState` (nothing to
//! show, with an optional call to action) and `Alert`
//! (inline severity banner). Both are presentation-only:
//! actions route by `ButtonId` through the normal dispatch
//! and dismissal is application-owned state.

use super::state::{BuildContext, StateStore};
use super::style::{ComponentStyle, ComponentVariant};
use super::{Button, Column, Expanded, Icon, IconButton, IconGlyph, Row, Surface, Text, Widget};
use crate::{ButtonId, Color, TextAlign, View};

/// Centered placeholder for empty collections/content:
/// large tinted icon, title, optional supporting message
/// and one optional action.
pub struct EmptyState {
    title: String,
    message: Option<String>,
    icon: IconGlyph,
    action: Option<(String, ButtonId)>,
    theme_override: Option<crate::MaterialTheme>,
}

impl EmptyState {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: None,
            icon: IconGlyph::Info,
            action: None,
            theme_override: None,
        }
    }

    pub fn icon(mut self, glyph: IconGlyph) -> Self {
        self.icon = glyph;
        self
    }

    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    pub fn action(mut self, label: impl Into<String>, id: ButtonId) -> Self {
        self.action = Some((label.into(), id));
        self
    }

    pub fn themed_with(mut self, theme: &crate::MaterialTheme) -> Self {
        self.theme_override = Some(theme.clone());
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let theme = self
            .theme_override
            .clone()
            .unwrap_or_else(|| ctx.theme().clone());
        let mut column = Column::new()
            .spacing(8)
            .cross_alignment(crate::CrossAxisAlignment::Center)
            .child(
                Icon::new(self.icon)
                    .size(48.0)
                    .color(theme.colors.on_surface_variant)
                    .build(),
            )
            .child(
                Text::new(self.title.clone())
                    .align(TextAlign::Center)
                    .style(theme.typography.title)
                    .color(theme.colors.on_surface)
                    .build(),
            );
        if let Some(message) = &self.message {
            column = column.child(
                Text::new(message.clone())
                    .align(TextAlign::Center)
                    .style(theme.typography.supporting)
                    .color(theme.colors.on_surface_variant)
                    .build(),
            );
        }
        if let Some((label, id)) = &self.action {
            column = column.child(
                Button::new(label.clone())
                    .id(*id)
                    .variant_with_theme(&theme, ComponentVariant::Secondary)
                    .build_with_context(ctx),
            );
        }
        column.build()
    }
}

impl Widget for EmptyState {
    fn build(self) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        EmptyState::build(self, &mut ctx)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        EmptyState::build(self, ctx)
    }
}

/// Alert severity; drives icon and tonal colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlertSeverity {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

impl AlertSeverity {
    fn default_icon(self) -> IconGlyph {
        match self {
            AlertSeverity::Info => IconGlyph::Info,
            AlertSeverity::Success => IconGlyph::Check,
            AlertSeverity::Warning => IconGlyph::Warning,
            AlertSeverity::Error => IconGlyph::Close,
        }
    }

    fn colors(self, theme: &crate::MaterialTheme) -> (Color, Color) {
        // (background, foreground). The scheme has no
        // success/warning roles yet, so those two pairs are
        // fixed accessible tints in both themes.
        match self {
            AlertSeverity::Info => (
                theme.colors.primary_container,
                theme.colors.on_primary_container,
            ),
            AlertSeverity::Success => (Color(215, 242, 220), Color(18, 80, 35)),
            AlertSeverity::Warning => (Color(255, 240, 200), Color(122, 80, 0)),
            AlertSeverity::Error => (Color(253, 230, 230), Color(146, 28, 28)),
        }
    }
}

/// Inline severity banner: icon, optional title, message,
/// optional action and optional dismiss button (all routed
/// by id; removing the alert is application state).
pub struct Alert {
    message: String,
    title: Option<String>,
    severity: AlertSeverity,
    icon: Option<IconGlyph>,
    action: Option<(String, ButtonId)>,
    dismiss_id: Option<ButtonId>,
    theme_override: Option<crate::MaterialTheme>,
}

impl Alert {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            title: None,
            severity: AlertSeverity::Info,
            icon: None,
            action: None,
            dismiss_id: None,
            theme_override: None,
        }
    }

    pub fn severity(mut self, severity: AlertSeverity) -> Self {
        self.severity = severity;
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn icon(mut self, glyph: IconGlyph) -> Self {
        self.icon = Some(glyph);
        self
    }

    pub fn action(mut self, label: impl Into<String>, id: ButtonId) -> Self {
        self.action = Some((label.into(), id));
        self
    }

    /// Close (X) button identity; the application removes
    /// the alert from its state when it activates.
    pub fn dismiss(mut self, id: ButtonId) -> Self {
        self.dismiss_id = Some(id);
        self
    }

    pub fn themed_with(mut self, theme: &crate::MaterialTheme) -> Self {
        self.theme_override = Some(theme.clone());
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let theme = self
            .theme_override
            .clone()
            .unwrap_or_else(|| ctx.theme().clone());
        let (background, foreground) = self.severity.colors(&theme);
        let icon = self.icon.unwrap_or_else(|| self.severity.default_icon());

        let mut texts = Column::new().spacing(2).stretch();
        if let Some(title) = &self.title {
            texts = texts.child(
                Text::new(title.clone())
                    .style(theme.typography.label)
                    .color(foreground)
                    .build(),
            );
        }
        texts = texts.child(
            Text::new(self.message.clone())
                .style(theme.typography.body)
                .color(foreground)
                .build(),
        );

        let mut row = Row::new()
            .spacing(12)
            .cross_alignment(crate::CrossAxisAlignment::Start)
            .child(Icon::new(icon).size(20.0).color(foreground).build())
            .child(Expanded::new(texts.build()));
        if let Some((label, id)) = &self.action {
            let action_style = ComponentStyle::new().content_color(foreground);
            row = row.child(
                Button::new(label.clone())
                    .id(*id)
                    .variant_with_theme(&theme, ComponentVariant::Ghost)
                    .control_style(action_style)
                    .build_with_context(ctx),
            );
        }
        if let Some(id) = self.dismiss_id {
            row = row.child(
                IconButton::new(id, IconGlyph::Close, "Dismiss alert")
                    .size(20.0)
                    .color(foreground)
                    .build(ctx),
            );
        }

        Surface::new()
            .color(background)
            .radius(crate::widgets::logical_px(theme.tokens.shape.small))
            .padding(theme.tokens.spacing.md.round() as usize)
            .child(row.build())
            .build()
    }
}

impl Widget for Alert {
    fn build(self) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        Alert::build(self, &mut ctx)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        Alert::build(self, ctx)
    }
}
