//! Skeleton (M07.4): a pulsing placeholder block for
//! loading states. The pulse reuses the existing
//! animation infrastructure (one controller claimed by
//! widget key, PingPong repeat); with reduced motion it
//! renders statically instead of claiming a controller.

use std::time::Duration;

use super::animation::{AnimationSpec, Curve, Repeat};
use super::state::{BuildContext, StateStore};
use super::{SizedBox, Widget, WidgetKey};
use crate::{Color, View};

/// Pulsing rounded placeholder. Width is parent-driven
/// unless set explicitly; height defaults to one text line.
pub struct Skeleton {
    key: WidgetKey,
    width: Option<usize>,
    height: usize,
    radius: usize,
    color: Option<Color>,
}

impl Skeleton {
    pub fn new(key: WidgetKey) -> Self {
        Self {
            key,
            width: None,
            height: 16,
            radius: 4,
            color: None,
        }
    }

    pub fn width(mut self, pixels: usize) -> Self {
        self.width = Some(pixels);
        self
    }

    pub fn height(mut self, pixels: usize) -> Self {
        self.height = pixels.max(1);
        self
    }

    pub fn radius(mut self, pixels: usize) -> Self {
        self.radius = pixels;
        self
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let theme = ctx.theme().clone();
        let color = self.color.unwrap_or(theme.colors.secondary_container);
        let opacity = if ctx.reduced_motion() {
            170
        } else {
            let spec = AnimationSpec::repeating(
                Duration::from_millis(1400),
                Curve::EaseInOut,
                Repeat::PingPong,
            );
            // Derived claim key (animation claims must not
            // collide with a widget state claim on `key`).
            let anim_key = WidgetKey::new(
                self.key.scope().to_string(),
                format!("{}#skeleton", self.key.name()),
            );
            let controller = ctx.animation(&anim_key, spec);
            controller.play_if_new();
            let t = spec.curve.transform(controller.progress());
            (90.0 + 165.0 * t.clamp(0.0, 1.0)).round() as u8
        };
        let mut block = SizedBox::new()
            .height(self.height)
            .rounded(self.radius)
            .background(color);
        if let Some(width) = self.width {
            block = block.width(width);
        }
        block.build().opacity(opacity)
    }
}

impl Widget for Skeleton {
    fn build(self) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        Skeleton::build(self, &mut ctx)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        Skeleton::build(self, ctx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::{DiagnosticsInfo, StateStore};

    #[test]
    fn reduced_motion_claims_no_animation() {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        let diagnostics = DiagnosticsInfo {
            reduced_motion: true,
            ..DiagnosticsInfo::default()
        };
        ctx.set_diagnostics(diagnostics);
        let view = Skeleton::new(WidgetKey::new("test", "sk")).build(&mut ctx);
        let outcome = ctx.finish(&view).expect("build finishes");
        assert!(
            outcome.animation_handles.is_empty(),
            "reduced motion renders statically without claiming a controller"
        );
    }

    #[test]
    fn normal_motion_claims_one_pulse_controller() {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        let view = Skeleton::new(WidgetKey::new("test", "sk")).build(&mut ctx);
        let outcome = ctx.finish(&view).expect("build finishes");
        assert_eq!(outcome.animation_handles.len(), 1);
    }
}
