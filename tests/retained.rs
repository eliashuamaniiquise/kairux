//! M06.3 retained-rendering contracts: whole-frame reuse skips
//! composition, partial execution skips disjoint commands and
//! matches a fresh full render exactly (CPU), damage follows
//! device-space bounds (transforms, large blur margins),
//! removed content leaves no stale pixels, and retention is
//! bounded by count and bytes.

use kairux::Frame;
use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::prelude::*;
use kairux::runtime::Runtime;
use kairux::widgets::{Button, Column, Custom, Positioned, Row, SizedBox, Stack, Text, Transform};

fn cpu_config(w: u32, h: u32) -> AppConfig {
    format!("width = {w}\nheight = {h}\ntheme = light\nfont = roboto\nbackend = cpu")
        .parse()
        .unwrap()
}

fn fresh_pixels(scene: &View, w: usize, h: usize) -> Vec<Color> {
    let mut frame = Frame::new(w, h, Color(250, 250, 250)).unwrap();
    frame.render(scene).unwrap();
    frame.pixels().to_vec()
}

fn rows_scene(changed: usize) -> View {
    let mut col = Column::new().spacing(2).padding(4);
    for i in 0..120usize {
        let label = if i == changed {
            "CHANGED ROW WITH SOME TEXT".to_string()
        } else {
            format!("row {i} with some measured text here")
        };
        col = col.child(
            Row::new()
                .spacing(4)
                .child(Text::new(label).build())
                .child(
                    Button::new(format!("B{i}"))
                        .id(ButtonId(1000 + i as u64))
                        .build(),
                )
                .build(),
        );
    }
    col.build()
}

struct StaticApp;

impl Application for StaticApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        Column::new()
            .padding(12)
            .child(Text::new("retained registrations").build())
            .child(Button::new("Press me").id(ButtonId(7)).build())
            .build()
    }
}

#[test]
fn reuse_skips_composition_and_keeps_registrations() {
    let mut runtime = Runtime::new(cpu_config(320, 300), StaticApp).unwrap();
    let pixels_before = runtime.frame().pixels().to_vec();
    runtime.render().unwrap();
    let stats = runtime.frame().frame_stats();
    assert!(stats.reused_frame, "identical frame must reuse: {stats:?}");
    assert_eq!(stats.requested_plan, "reuse");
    assert_eq!(stats.executed_plan, "reuse");
    assert_eq!(stats.commands_scanned, 0, "reuse must not scan commands");
    assert_eq!(stats.commands_executed, 0);
    assert_eq!(
        stats.composition_duration,
        std::time::Duration::ZERO,
        "reuse must skip the compositor walk entirely"
    );
    assert_eq!(runtime.frame().pixels(), pixels_before.as_slice());
    // Registrations from the composed frame survive a reuse frame:
    // grid-probe for the button exactly as hit testing does.
    let (w, h) = runtime.dimensions();
    let mut found = None;
    'outer: for y in (0..h).step_by(3) {
        for x in (0..w).step_by(3) {
            runtime.pointer_down(x, y);
            let hit = runtime.pressed_button();
            runtime.pointer_cancel();
            if hit == Some(ButtonId(7)) {
                found = hit;
                break 'outer;
            }
        }
    }
    assert_eq!(
        found,
        Some(ButtonId(7)),
        "button registration must survive reuse"
    );
}

struct LabelApp {
    label: &'static str,
}

impl Application for LabelApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        SizedBox::new()
            .size(40, 40)
            .background(Color(220, 30, 30))
            .build()
            .semantics(kairux::SemanticsDesc {
                label: Some(self.label.to_string()),
                ..Default::default()
            })
    }
}

#[test]
fn semantics_only_change_busts_reuse_and_refreshes_tree() {
    // M06.4 §5: a semantics-only change alters no pixel and no
    // layout, but ReusePrevious would otherwise retain the stale
    // semantics registrations from the previous composition.
    let mut runtime = Runtime::new(cpu_config(120, 120), LabelApp { label: "before" }).unwrap();
    let tree = runtime.semantics_tree();
    assert!(tree.iter().any(|n| n.label.as_deref() == Some("before")));
    runtime.application_mut().label = "after";
    runtime.rebuild().unwrap();
    let stats = runtime.frame().frame_stats();
    assert!(
        !stats.reused_frame && stats.executed_plan == "full",
        "semantics-only change must recompose: plan={} fallback={}",
        stats.executed_plan,
        stats.fallback_reason
    );
    assert_eq!(stats.fallback_reason, "binding-changed");
    let tree = runtime.semantics_tree();
    assert!(
        tree.iter().any(|n| n.label.as_deref() == Some("after")),
        "semantics tree must carry the new label: {tree:?}"
    );
    assert!(!tree.iter().any(|n| n.label.as_deref() == Some("before")));
}

#[test]
fn missing_glyph_renders_tofu_without_failing_frame() {
    // TYP-01: emoji absent from Roboto renders .notdef and the
    // rest of the frame still presents (previously a hard error).
    let scene = Text::new("A😀B").build();
    let mut frame = Frame::new(200, 80, Color(250, 250, 250)).unwrap();
    frame.render(&scene).unwrap();
    let pixels = frame.pixels();
    assert!(
        pixels.iter().any(|p| *p != Color(250, 250, 250)),
        "text with an unmapped emoji must still paint (tofu + neighbours)"
    );
    let stats = frame.frame_stats();
    assert!(stats.draw_commands > 0);
}

#[test]
fn partial_skips_disjoint_commands_and_matches_full() {
    let mut frame = Frame::new(320, 760, Color(250, 250, 250)).unwrap();
    frame.render(&rows_scene(usize::MAX)).unwrap();
    frame.render(&rows_scene(10)).unwrap();
    let stats = frame.frame_stats();
    assert!(
        stats.partial_raster,
        "small change in a large scene must go partial: plan={} fallback={} full={} regions={}",
        stats.executed_plan, stats.fallback_reason, stats.damage_full, stats.damage_regions
    );
    assert_eq!(stats.executed_plan, "partial");
    assert_eq!(stats.requested_plan, "partial");
    assert!(
        stats.commands_skipped > 0,
        "disjoint rows must be skipped, executed={} skipped={} scanned={}",
        stats.commands_executed,
        stats.commands_skipped,
        stats.commands_scanned
    );
    assert!(stats.commands_executed < stats.draw_commands);
    assert_eq!(
        frame.pixels(),
        fresh_pixels(&rows_scene(10), 320, 760).as_slice(),
        "partial output must equal a fresh full render exactly"
    );
}

#[test]
fn translucent_overlay_move_matches_full() {
    fn scene(left: usize) -> View {
        Stack::new()
            .child(
                Positioned::new(
                    SizedBox::new()
                        .size(160, 160)
                        .background(Color(230, 40, 40))
                        .build(),
                )
                .left(0)
                .top(0),
            )
            .child(
                Positioned::new(
                    SizedBox::new()
                        .size(80, 80)
                        .background(Color(40, 80, 230))
                        .build()
                        .opacity(128),
                )
                .left(left)
                .top(40),
            )
            .build()
    }
    let mut frame = Frame::new(200, 200, Color(250, 250, 250)).unwrap();
    frame.render(&scene(10)).unwrap();
    frame.render(&scene(70)).unwrap();
    assert_eq!(
        frame.pixels(),
        fresh_pixels(&scene(70), 200, 200).as_slice(),
        "moved translucent overlay must leave no stale or double-blended pixels"
    );
}

#[test]
fn removed_content_leaves_no_stale_pixels() {
    fn with_box() -> View {
        Column::new()
            .child(
                SizedBox::new()
                    .size(60, 40)
                    .background(Color(220, 30, 30))
                    .build(),
            )
            .child(Text::new("after").build())
            .build()
    }
    fn without_box() -> View {
        Column::new().child(Text::new("after").build()).build()
    }
    let mut frame = Frame::new(200, 200, Color(250, 250, 250)).unwrap();
    frame.render(&with_box()).unwrap();
    frame.render(&without_box()).unwrap();
    let stats = frame.frame_stats();
    assert!(!stats.reused_frame);
    assert_eq!(
        frame.pixels(),
        fresh_pixels(&without_box(), 200, 200).as_slice(),
        "removed box and shifted sibling must repaint exactly"
    );
}

#[test]
fn transformed_move_damages_device_bounds_and_partials() {
    fn scene(dx: f32, dy: f32) -> View {
        Column::new()
            .padding(16)
            .child(Text::new("anchor text").build())
            .child(
                Transform::new()
                    .rotation(0.4)
                    .translation(dx, dy)
                    .child(SizedBox::new().size(50, 50).background(Color(30, 180, 60))),
            )
            .build()
    }
    let mut frame = Frame::new(320, 240, Color(250, 250, 250)).unwrap();
    frame.render(&scene(10.0, 8.0)).unwrap();
    frame.render(&scene(26.0, 18.0)).unwrap();
    let stats = frame.frame_stats();
    assert!(
        !stats.damage_full,
        "small transformed move must stay local damage (transform-aware bounds)"
    );
    assert!(
        stats.partial_raster,
        "CPU partial must cover transformed content: plan={} fallback={}",
        stats.executed_plan, stats.fallback_reason
    );
    assert_eq!(
        frame.pixels(),
        fresh_pixels(&scene(26.0, 18.0), 320, 240).as_slice(),
        "transformed partial must equal a fresh full render exactly"
    );
}

#[test]
fn large_blur_damage_matches_full() {
    fn scene(color: Color) -> View {
        Column::new()
            .padding(170)
            .child(
                SizedBox::new()
                    .size(40, 40)
                    .background(color)
                    .build()
                    .blur(120.0),
            )
            .build()
    }
    let mut frame = Frame::new(400, 400, Color(250, 250, 250)).unwrap();
    frame.render(&scene(Color(230, 40, 40))).unwrap();
    frame.render(&scene(Color(40, 80, 230))).unwrap();
    assert_eq!(
        frame.pixels(),
        fresh_pixels(&scene(Color(40, 80, 230)), 400, 400).as_slice(),
        "blur fringe beyond the old 256px margin cap must not go stale"
    );
}

struct SolidCustom(Color);

impl kairux::CustomPaint for SolidCustom {
    fn measure(&self) -> (usize, usize) {
        (40, 30)
    }
    fn paint(&self, canvas: &mut dyn kairux::PaintSink) {
        canvas.draw_rect(
            kairux::Rect::new(0.0, 0.0, 40.0, 30.0),
            &kairux::Paint::solid(self.0),
        );
    }
}

#[test]
fn custom_paint_fallback_is_reported_honestly() {
    let mut frame = Frame::new(60, 50, Color(9, 9, 12)).unwrap();
    let red = Custom::from_paint(SolidCustom(Color(220, 20, 20))).build();
    let blue = Custom::from_paint(SolidCustom(Color(20, 20, 220))).build();
    frame.render(&red).unwrap();
    let first = frame.pixels().to_vec();
    frame.render(&blue).unwrap();
    let stats = frame.frame_stats();
    assert_eq!(stats.executed_plan, "full");
    assert_eq!(
        stats.fallback_reason, "custom-paint",
        "custom scenes cannot be fingerprinted, so reuse must be reported as downgraded"
    );
    assert_ne!(frame.pixels(), first.as_slice());
}

struct ManyRects;

impl kairux::CustomPaint for ManyRects {
    fn measure(&self) -> (usize, usize) {
        (320, 200)
    }
    fn paint(&self, canvas: &mut dyn kairux::PaintSink) {
        for i in 0..60_000u32 {
            let color = if i % 2 == 0 {
                Color(200, 60, 60)
            } else {
                Color(60, 60, 200)
            };
            canvas.draw_rect(
                kairux::Rect::new(10.0, 10.0, 20.0, 20.0),
                &kairux::Paint::solid(color),
            );
        }
    }
}

#[test]
fn oversized_scene_is_not_retained() {
    // 60k path commands stay under the count cap but blow the
    // byte budget (path verb storage), so retention must drop.
    let scene = Custom::from_paint(ManyRects).build();
    let mut frame = Frame::new(320, 200, Color(250, 250, 250)).unwrap();
    frame.render(&scene).unwrap();
    let stats = frame.frame_stats();
    assert_eq!(
        stats.retained_commands, 0,
        "over-budget scenes must drop retention instead of growing without bound (draw={})",
        stats.draw_commands
    );
    frame.render(&scene).unwrap();
    let stats = frame.frame_stats();
    assert!(
        !stats.reused_frame && stats.executed_plan == "full",
        "without retention the identical huge scene must execute in full"
    );
    assert_eq!(stats.commands_executed, stats.draw_commands);
}

// --- Reuse propagation (M09.1) ------------------------------------------------

#[test]
fn reuse_frame_propagates_lifetime_fields_without_execution() {
    let mut runtime = Runtime::new(cpu_config(320, 300), StaticApp).unwrap();
    runtime.render().unwrap();
    let first = runtime.frame().frame_stats();
    runtime.render().unwrap();
    let reused = runtime.frame().frame_stats();
    assert!(
        reused.reused_frame,
        "identical frame must reuse: {reused:?}"
    );
    assert_eq!(
        reused.gpu_execution_duration, None,
        "no execution to attribute"
    );
    assert_eq!(reused.gpu_time_ns, 0, "no stale GPU timestamp on reuse");
    assert_eq!(reused.raster_duration, std::time::Duration::ZERO);
    assert_eq!(reused.commands_executed, 0);
    assert_eq!(
        reused.draw_commands, first.draw_commands,
        "draw count carried"
    );
    assert_eq!(reused.retained_commands, first.retained_commands);
    assert_eq!(
        reused.surfaces_allocated, first.surfaces_allocated,
        "lifetime carried"
    );
    assert_eq!(
        reused.gpu_memory_bytes, first.gpu_memory_bytes,
        "gauge carried"
    );
    assert_eq!(
        reused.intermediate_bytes, first.intermediate_bytes,
        "gauge carried"
    );
    assert_eq!(
        reused.peak_intermediate_bytes, reused.intermediate_bytes,
        "peak of a reuse frame is its live gauge, not a phantom peak"
    );
    assert_eq!(
        reused.gpu_submissions, first.gpu_submissions,
        "lifetime carried"
    );
}
