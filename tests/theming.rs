//! Phase 07A: design-token resolution, subtree derivation,
//! dynamic theme changes (paint invalidation) and Material
//! compatibility (defaults render exactly like legacy).

use kairux::material::MaterialTheme;
use kairux::{Color, Frame};

#[test]
fn default_tokens_match_legacy_helper_values() {
    let theme = MaterialTheme::light();
    assert_eq!(theme.tokens.shape.large, 16.0, "card radius");
    assert_eq!(theme.tokens.shape.medium, 12.0, "button radius");
    assert_eq!(theme.tokens.elevation.card, 2);
    assert_eq!(theme.tokens.opacity.pressed_overlay, 46);
    assert_eq!(theme.tokens.component.button_padding, 14.0);
    assert_eq!(theme.tokens.component.card_padding, 16.0);
    assert_eq!(theme.tokens.component.avatar_size, 40.0);
    assert_eq!(theme.tokens.spacing.md, 16.0);
    assert_eq!(theme.tokens.motion.medium, 200);
    // Dark shares the same token scales.
    assert_eq!(
        MaterialTheme::dark().tokens,
        MaterialTheme::light().tokens,
        "token scales are theme-independent by default"
    );
}

#[test]
fn accent_derivation_picks_contrast_and_mixes_container() {
    let dark_accent = MaterialTheme::light().with_accent(Color(88, 101, 242));
    assert_eq!(dark_accent.colors.primary, Color(88, 101, 242));
    assert_eq!(dark_accent.colors.on_primary, Color(255, 255, 255));
    // Container is accent mixed 18% over the surface.
    let c = dark_accent.colors.primary_container;
    assert!(c.2 > c.0 && c.2 > 150, "container stays blurple: {c:?}");

    let light_accent = MaterialTheme::light().with_accent(Color(250, 240, 200));
    assert_eq!(
        light_accent.colors.on_primary,
        Color(18, 20, 24),
        "light accent gets dark text"
    );
}

#[test]
fn font_scale_multiplies_all_roles() {
    let base = MaterialTheme::light().typography.body.size;
    let scaled = MaterialTheme::light().with_font_scale(1.5);
    assert_eq!(scaled.typography.body.size, base * 1.5);
    assert_eq!(scaled.typography.label.size, 12.0 * 1.5);
    // Invalid scales are a no-op.
    let unchanged = MaterialTheme::light().with_font_scale(0.0);
    assert_eq!(unchanged.typography.body.size, base);
    let unchanged = MaterialTheme::light().with_font_scale(f32::NAN);
    assert_eq!(unchanged.typography.body.size, base);
}

#[test]
fn derived_subtree_theme_does_not_mutate_parent() {
    let parent = MaterialTheme::dark();
    let parent_primary = parent.colors.primary;
    let child = parent.derived(|theme| {
        theme.colors.primary = Color(255, 0, 0);
        theme.tokens.spacing.md = 4.0;
        theme.tokens.shape.large = 2.0;
    });
    assert_eq!(parent.colors.primary, parent_primary, "parent untouched");
    assert_eq!(parent.tokens.spacing.md, 16.0);
    assert_eq!(child.colors.primary, Color(255, 0, 0));
    assert_eq!(child.tokens.spacing.md, 4.0);
    assert_eq!(child.tokens.shape.large, 2.0);
}

fn render_card(theme: &MaterialTheme) -> Vec<Color> {
    let view = theme.card(
        kairux::widgets::Column::new()
            .spacing(8)
            .child(theme.text("Hola tokens"))
            .child(theme.filled_tonal_button(kairux::ButtonId(77), "Acción"))
            .build(),
    );
    let mut frame = Frame::new(240, 120, Color(240, 240, 240)).unwrap();
    frame.render(&view).unwrap();
    frame.pixels().to_vec()
}

#[test]
fn theme_change_repaints_and_back_restores_exactly() {
    let light = MaterialTheme::light();
    let first = render_card(&light);
    let accent = light.clone().with_accent(Color(200, 30, 30));
    let second = render_card(&accent);
    assert_ne!(first, second, "accent change must repaint");
    // Compact spacing derivation also repaints (layout+paint).
    let compact = light.derived(|theme| {
        theme.tokens.component.card_padding = 4.0;
        theme.tokens.shape.large = 2.0;
    });
    assert_ne!(render_card(&compact), first);
    // Back to the original theme: pixel-exact restoration
    // (no stale retained pixels from the other theme).
    let restored = render_card(&light);
    assert_eq!(restored, first);
}
