//! Surface (M07.2): semantic colored plane over the existing
//! `Container` — no second container implementation. Theme
//! tone colors resolve from `ColorScheme` roles; explicit
//! color overrides always win (ADR-010 precedence). Prefer
//! `Surface` for tonal planes (cards' backgrounds, sheets,
//! panels), `Card` when a titled/templated card structure is
//! needed, and raw `Container` for bespoke stacking.

use crate::material::MaterialTheme;
use crate::widgets::style::ComponentStyle;
use crate::widgets::{BuildContext, Container, Widget};
use crate::{ColorA, View};

/// Semantic surface tone, mapped to `ColorScheme` roles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SurfaceTone {
    /// `colors.surface` (default).
    #[default]
    Surface,
    /// `colors.elevated`.
    Elevated,
    /// `colors.primary_container`.
    PrimaryContainer,
    /// `colors.secondary_container`.
    SecondaryContainer,
    /// `colors.tertiary_container`.
    TertiaryContainer,
}

impl SurfaceTone {
    fn color(self, theme: &MaterialTheme) -> crate::Color {
        let c = &theme.colors;
        match self {
            SurfaceTone::Surface => c.surface,
            SurfaceTone::Elevated => c.elevated,
            SurfaceTone::PrimaryContainer => c.primary_container,
            SurfaceTone::SecondaryContainer => c.secondary_container,
            SurfaceTone::TertiaryContainer => c.tertiary_container,
        }
    }
}

/// A tonal plane: themed background, corner radius, padding,
/// outline and elevation around one child. Alpha < 255 in an
/// explicit color folds into group opacity (M07.1 style
/// semantics — the core `View` background is opaque), so
/// translucent surfaces fade the whole surface layer; there
/// is no per-fill alpha in the current View model.
pub struct Surface {
    child: Option<View>,
    tone: SurfaceTone,
    color: Option<ColorA>,
    padding: Option<usize>,
    radius: Option<usize>,
    elevation: Option<u8>,
    outline: Option<ColorA>,
    control_style: ComponentStyle,
    theme_override: Option<MaterialTheme>,
    modifiers: super::modifiers::ViewModifiers,
}

impl Surface {
    pub fn new() -> Self {
        Self {
            child: None,
            tone: SurfaceTone::Surface,
            color: None,
            padding: None,
            radius: None,
            elevation: None,
            outline: None,
            control_style: ComponentStyle::new(),
            theme_override: None,
            modifiers: super::modifiers::ViewModifiers::default(),
        }
    }

    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    pub fn child_ctx(
        mut self,
        ctx: &mut BuildContext,
        child: impl crate::CtxWidget,
    ) -> Self {
        self.child = Some(child.build_with_context(ctx));
        self
    }

    /// Semantic tone role (used when no explicit color set).
    pub fn tone(mut self, tone: SurfaceTone) -> Self {
        self.tone = tone;
        self
    }

    /// Explicit background color (wins over the tone role).
    pub fn color(mut self, color: impl Into<ColorA>) -> Self {
        self.color = Some(color.into());
        self
    }

    /// Uniform padding in logical pixels.
    pub fn padding(mut self, pixels: usize) -> Self {
        self.padding = Some(pixels);
        self
    }

    /// Corner radius in logical pixels (default: theme
    /// `shape.medium` in context builds, 0 in pure builds).
    pub fn radius(mut self, pixels: usize) -> Self {
        self.radius = Some(pixels);
        self
    }

    /// Shadow elevation depth (engine depth levels).
    pub fn elevation(mut self, depth: u8) -> Self {
        self.elevation = Some(depth);
        self
    }

    /// Border color. Alpha < 255 folds into group opacity
    /// (see the type-level limitation note).
    pub fn outline(mut self, color: impl Into<ColorA>) -> Self {
        self.outline = Some(color.into());
        self
    }

    /// Component style layer (below explicit setters).
    pub fn control_style(mut self, style: ComponentStyle) -> Self {
        self.control_style = style;
        self
    }

    /// Explicit theme override (ADR-010 top precedence).
    pub fn themed_with(mut self, theme: &MaterialTheme) -> Self {
        self.theme_override = Some(theme.clone());
        self
    }

    /// Flex weight in a stack parent.
    pub fn flex(mut self, weight: u32) -> Self {
        self.modifiers.set_flex(weight);
        self
    }

    fn finish(self, theme: Option<&MaterialTheme>) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        let mut container = Container::new().child(child);
        if let Some(color) = self.color {
            container = container.background(color);
        } else if let Some(theme) = theme {
            container = container.background(self.tone.color(theme));
        }
        if let Some(padding) = self.padding {
            container = container.padding(padding);
        }
        let radius = match (self.radius, theme) {
            (Some(r), _) => r,
            (None, Some(theme)) => {
                crate::widgets::logical_px(theme.tokens.shape.medium)
            }
            (None, None) => 0,
        };
        if radius > 0 {
            container = container.rounded(radius);
        }
        if let Some(elevation) = self.elevation {
            container = container.elevation(elevation);
        }
        if let Some(outline) = self.outline {
            container = container.outline(outline);
        }
        let mut view = container.build();
        if !self.control_style.is_empty() {
            // Style layer applies over the composed surface
            // through the shared modifier path.
            let mut modifiers = self.modifiers;
            modifiers.apply_style(&crate::widgets::ResolvedStyle::resolve(&[
                self.control_style,
            ]));
            view = modifiers.apply(view);
        } else {
            view = self.modifiers.apply(view);
        }
        view
    }

    pub fn build(self) -> View {
        // Pure build: explicit color only (no theme in scope);
        // context builds are the norm in apps.
        self.finish(None)
    }

    pub fn build_with_context(self, ctx: &mut BuildContext) -> View {
        let theme = self
            .theme_override
            .clone()
            .unwrap_or_else(|| ctx.theme().clone());
        self.finish(Some(&theme))
    }
}

impl Default for Surface {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for Surface {
    fn build(self) -> View {
        Surface::build(self)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        Surface::build_with_context(self, ctx)
    }
}
