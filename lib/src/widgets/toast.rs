//! Toast (M07.4): a short inverse-surface message panel
//! composed through the existing `Snackbar` overlay kind.
//! Lifetime stays application-owned (push/pop its
//! `OverlayStack` entry); `expires_after` optionally
//! drives automatic dismissal through the existing
//! animation infrastructure: the overlay claims a
//! one-shot controller and stops producing a view once it
//! completes, after which no frames remain scheduled for
//! it. Expiration durations are functional, not
//! decorative, so reduced-motion settings do not collapse
//! them.

use std::time::Duration;

use super::animation::{AnimationSpec, Curve};
use super::state::{BuildContext, StateStore};
use super::style::{ComponentStyle, ComponentVariant};
use super::{Button, Expanded, Icon, IconGlyph, OverlayKind, OverlayView, Row, Surface, Text, Widget};
use crate::{ButtonId, View};
use super::WidgetKey;

/// Transient message bar: inverse colors (surface role on
/// `on_surface` background, inverted in dark themes), an
/// optional leading icon, and an optional inline action.
pub struct Toast {
    message: String,
    icon: Option<IconGlyph>,
    action: Option<(String, ButtonId)>,
    expires: Option<(WidgetKey, Duration)>,
    theme_override: Option<crate::MaterialTheme>,
}

impl Toast {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            icon: None,
            action: None,
            expires: None,
            theme_override: None,
        }
    }

    pub fn icon(mut self, glyph: IconGlyph) -> Self {
        self.icon = Some(glyph);
        self
    }

    /// Inline action button (label + stable id). The
    /// application typically pops the toast entry (and
    /// performs its action) from `on_click`.
    pub fn action(mut self, label: impl Into<String>, id: ButtonId) -> Self {
        self.action = Some((label.into(), id));
        self
    }

    /// Automatic dismissal after `duration` (claimed
    /// through the animation infrastructure under `key`;
    /// the app prunes its entry when `overlay` returns
    /// `None`). Rebuilding with the same key continues
    /// the same countdown.
    pub fn expires_after(mut self, key: WidgetKey, duration: Duration) -> Self {
        self.expires = Some((key, duration));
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
        let fg = theme.colors.surface;
        let mut row = Row::new()
            .spacing(12)
            .cross_alignment(crate::CrossAxisAlignment::Center);
        if let Some(glyph) = self.icon {
            row = row.child(Icon::new(glyph).size(20.0).color(fg).build());
        }
        row = row.child(
            Expanded::new(
                Text::new(self.message.clone())
                    .style(theme.typography.body)
                    .color(fg)
                    .build(),
            ),
        );
        if let Some((label, id)) = &self.action {
            let action_style = ComponentStyle::new().content_color(fg);
            row = row.child(
                Button::new(label.clone())
                    .id(*id)
                    .variant_with_theme(&theme, ComponentVariant::Ghost)
                    .control_style(action_style)
                    .build_with_context(ctx),
            );
        }
        Surface::new()
            .color(theme.colors.on_surface)
            .radius(crate::widgets::logical_px(theme.tokens.shape.small))
            .padding(theme.tokens.spacing.md.round() as usize)
            .elevation(2)
            .child(row.build())
            .build()
    }

    /// Wraps the panel as a non-modal `Snackbar` overlay.
    /// Returns `None` once an `expires_after` countdown
    /// has completed: the application should then pop its
    /// entry (no further frames are scheduled for it).
    pub fn overlay(self, ctx: &mut BuildContext) -> Option<OverlayView> {
        if let Some((key, duration)) = &self.expires {
            let anim_key = WidgetKey::new(
                key.scope().to_string(),
                format!("{}#toast-expiry", key.name()),
            );
            let controller = ctx.animation(
                &anim_key,
                AnimationSpec::new(*duration, Curve::Linear).functional(),
            );
            controller.play_if_new();
            if controller.is_completed() {
                return None;
            }
        }
        let panel = self.build(ctx);
        Some(OverlayView::new(OverlayKind::Snackbar, panel).modal(false))
    }
}

impl Widget for Toast {
    fn build(self) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        Toast::build(self, &mut ctx)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        Toast::build(self, ctx)
    }
}
