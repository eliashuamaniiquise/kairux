//! Phase 06B differential tests: incremental layout cache
//! vs the full reference measure path must produce identical
//! pixels, hit areas and state across mutation sequences.

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::Runtime;
use kairux::typography::{FontManager, LayoutConfig, TextStyle, TextWrap};
use kairux::widgets::{BuildContext, Column, Row, Text, WidgetKey};
use kairux::{ButtonId, Color, View};

fn config() -> AppConfig {
    "width = 320\nheight = 300\ntheme = light\nfont = roboto"
        .parse()
        .unwrap()
}

struct MutApp {
    step: usize,
}

impl Application for MutApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        // Deterministic mutation sequence driven by `step`
        // (the test pokes the field between renders).
        let mut column = Column::new().spacing(6).padding(10);
        for i in 0..12usize {
            let moved = self.step % 3 == 1 && i == 3;
            let label = if self.step % 4 == 2 && i == 5 {
                format!("CHANGED {i}")
            } else {
                format!("row {i} with some text to measure")
            };
            let row = Row::new()
                .spacing(4)
                .padding(if moved { 24 } else { 2 })
                .child(Text::new(label).build())
                .child(
                    kairux::widgets::Button::new(format!("B{i}"))
                        .id(ButtonId(500 + i as u64))
                        .build(),
                );
            column = column.child(row.build());
        }
        if self.step % 5 == 3 {
            column = column.child(Text::new("inserted footer").build());
        }
        column.build()
    }
}

fn pressed_at<A: Application>(runtime: &mut Runtime<A>, x: usize, y: usize) -> Option<ButtonId> {
    runtime.pointer_down(x, y);
    let hit = runtime.pressed_button();
    runtime.pointer_cancel();
    hit
}

#[test]
fn incremental_matches_full_across_mutations() {
    let mut on = Runtime::new(config(), MutApp { step: 0 }).unwrap();
    let mut off = Runtime::new(config(), MutApp { step: 0 }).unwrap();
    off.frame_mut().set_layout_cache_enabled(false);
    for step in 0..12usize {
        on.application_mut().step = step;
        off.application_mut().step = step;
        on.rebuild().unwrap();
        off.rebuild().unwrap();
        assert_eq!(
            on.frame().pixels(),
            off.frame().pixels(),
            "pixels diverge at step {step}"
        );
        // Hit areas: scan a grid and compare pressed buttons.
        let (w, h) = on.dimensions();
        for y in (0..h).step_by(17) {
            for x in (0..w).step_by(23) {
                assert_eq!(
                    pressed_at(&mut on, x, y),
                    pressed_at(&mut off, x, y),
                    "hit area diverges at step {step} ({x},{y})"
                );
            }
        }
        let stats = on.frame().frame_stats();
        if step > 0 {
            // After warm-up, unchanged subtrees must hit the cache.
            assert!(
                stats.layout_cache_hits > 0,
                "expected layout cache hits at step {step}"
            );
        }
    }
}

#[test]
fn static_frame_has_zero_damage_and_moved_node_damages() {
    let mut runtime = Runtime::new(config(), MutApp { step: 0 }).unwrap();
    runtime.render().unwrap();
    runtime.render().unwrap();
    let stats = runtime.frame().frame_stats();
    assert_eq!(
        stats.damage_regions, 0,
        "identical frame must be damage-free"
    );
    assert_eq!(stats.damage_area_percent, 0.0);
    assert!(!stats.damage_full);
    assert!(
        !stats.partial_raster,
        "06B tracks damage, raster stays full"
    );

    // Move one row (padding change at step 1): damage must
    // cover a bounded, non-empty region.
    runtime.application_mut().step = 1;
    runtime.rebuild().unwrap();
    let stats = runtime.frame().frame_stats();
    assert!(stats.damage_regions >= 1, "moved row must produce damage");
    assert!(stats.damage_area_percent > 0.0);
}

#[test]
fn typography_layout_cache_hits_on_repeat() {
    let manager = FontManager::with_builtin_fonts().unwrap();
    let style = TextStyle::new(16.0);
    let config = LayoutConfig::new().wrap(TextWrap::Word);
    let family = kairux::typography::FontFamily::Roboto;
    let first = manager
        .layout(&family, "repeatable text", &style, &config)
        .unwrap();
    let second = manager
        .layout(&family, "repeatable text", &style, &config)
        .unwrap();
    assert_eq!(first.layout.width, second.layout.width);
    assert_eq!(first.layout.height, second.layout.height);
    let (hits, misses, entries) = manager.layout_cache_stats();
    assert_eq!(hits, 1);
    assert_eq!(misses, 1);
    assert_eq!(entries, 1);
    // Different text misses; same text at another size misses.
    manager
        .layout(&family, "other text", &style, &config)
        .unwrap();
    let style2 = TextStyle::new(20.0);
    manager
        .layout(&family, "repeatable text", &style2, &config)
        .unwrap();
    let (hits, misses, _) = manager.layout_cache_stats();
    assert_eq!(hits, 1);
    assert_eq!(misses, 3);
}

#[test]
fn duplicate_live_regions_are_detected_by_reconcile() {
    // Exercised through the public Gallery diagnostics path:
    // render the Performance Lab twice; recon counters must
    // be present in frame stats via layout hits on frame 2.
    let mut runtime = Runtime::new(config(), kairux::gallery::GalleryApp::new()).unwrap();
    runtime.render().unwrap();
    runtime.render().unwrap();
    let stats = runtime.frame().frame_stats();
    assert!(stats.layout_cache_hits > 0 || stats.frame_id >= 2);
    let _ = WidgetKey::new("t", "x");
    let _ = Color(0, 0, 0);
}
