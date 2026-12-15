//! KPA-II.4B scroll reuse: eligible integer translations must
//! be pixel-identical to fresh full renders; everything else
//! falls back and stays exact via the ordinary plans.

#[path = "common/mod.rs"]
mod common;

use kairux::material::MaterialTheme;
use kairux::widgets::{
    Card, Column, Container, Custom, Expanded, LinearProgressIndicator, Row, Text, Transform,
    Widget,
};
use kairux::{Color, CustomPaint, Frame, Paint, PaintSink, Rect, View};

const W: usize = 480;
const H: usize = 800;
const BG: Color = Color(244, 244, 248);

fn card(theme: &MaterialTheme, n: usize, pct: u32) -> View {
    let content = Column::new()
        .spacing(6)
        .stretch()
        .child(
            Row::new()
                .spacing(8)
                .child(
                    Expanded::new(
                        Text::new(format!("Project card {n}"))
                            .style(theme.typography.label)
                            .color(theme.colors.on_surface)
                            .build(),
                    )
                    .build(),
                )
                .child(
                    Text::new("Client · Active")
                        .style(theme.typography.supporting)
                        .color(theme.colors.on_surface_variant)
                        .build(),
                )
                .build(),
        )
        .child(
            Row::new()
                .spacing(8)
                .child(
                    Expanded::new(
                        LinearProgressIndicator::new(pct as f32 / 100.0)
                            .progress_color(theme.colors.primary)
                            .track_color(theme.colors.primary_container)
                            .build(),
                    )
                    .build(),
                )
                .child(
                    Text::new(format!("{pct}%"))
                        .style(theme.typography.supporting)
                        .color(theme.colors.on_surface_variant)
                        .build(),
                )
                .build(),
        )
        .build();
    Card::new().themed(theme).child(content).build()
}

fn cards_view(theme: &MaterialTheme, offset: f32, pct: u32, header: bool) -> View {
    let mut col = Column::new().spacing(12);
    if header {
        col = col.child(
            Text::new("Fixed header")
                .style(theme.typography.title)
                .color(theme.colors.on_surface)
                .build(),
        );
    }
    let mut inner = Column::new().spacing(12);
    for n in 0..12 {
        inner = inner.child(card(theme, n, pct));
    }
    col = col.child(
        Transform::new()
            .translation(0.0, -offset)
            .child(inner.build())
            .build(),
    );
    col.build()
}

fn reference(theme: &MaterialTheme, offset: f32, pct: u32, header: bool, density: f32) -> Frame {
    let mut frame = Frame::new(W, H, BG).unwrap();
    if density != 1.0 {
        frame.resize_with_density_f32(W, H, density).unwrap();
    }
    frame
        .render(&cards_view(theme, offset, pct, header))
        .unwrap();
    frame
}

fn assert_matches(candidate: &Frame, reference: &Frame, label: &str) {
    assert_eq!(
        candidate.pixel_dimensions(),
        reference.pixel_dimensions(),
        "{label}: dimensions"
    );
    let (mut diff, mut max_delta) = (0usize, 0u8);
    for (a, b) in candidate.pixels().iter().zip(reference.pixels().iter()) {
        if a != b {
            diff += 1;
            for d in [a.0.abs_diff(b.0), a.1.abs_diff(b.1), a.2.abs_diff(b.2)] {
                max_delta = max_delta.max(d);
            }
        }
    }
    assert_eq!(
        (diff, max_delta),
        (0, 0),
        "{label}: candidate must be pixel-identical to full render"
    );
}

#[test]
fn integer_scroll_reuses_framebuffer_exactly() {
    let theme = MaterialTheme::light();
    let mut frame = Frame::new(W, H, BG).unwrap();
    for (step, offset) in [0.0f32, 37.0, 74.0, 111.0, 148.0].into_iter().enumerate() {
        frame
            .render(&cards_view(&theme, offset, 42, false))
            .unwrap();
        let stats = frame.frame_stats();
        assert_eq!(
            stats.scroll_blit,
            step > 0,
            "step {step} offset {offset}: blit expected only after a retained frame"
        );
        assert_matches(
            &frame,
            &reference(&theme, offset, 42, false, 1.0),
            "int scroll",
        );
    }
}

#[test]
fn direction_reversal_stays_exact() {
    let theme = MaterialTheme::light();
    let mut frame = Frame::new(W, H, BG).unwrap();
    for offset in [0.0f32, 37.0, 74.0, 37.0, 0.0, -20.0] {
        frame
            .render(&cards_view(&theme, offset, 42, false))
            .unwrap();
        assert_matches(
            &frame,
            &reference(&theme, offset, 42, false, 1.0),
            "reversal",
        );
    }
}

#[test]
fn fractional_translation_falls_back_exactly() {
    let theme = MaterialTheme::light();
    let mut frame = Frame::new(W, H, BG).unwrap();
    for offset in [0.0f32, 37.5, 75.0] {
        frame
            .render(&cards_view(&theme, offset, 42, false))
            .unwrap();
        assert!(
            !frame.frame_stats().scroll_blit,
            "fractional offsets must not blit (offset {offset})"
        );
        assert_matches(
            &frame,
            &reference(&theme, offset, 42, false, 1.0),
            "fractional",
        );
    }
}

#[test]
fn fixed_header_stays_exact() {
    let theme = MaterialTheme::light();
    let mut frame = Frame::new(W, H, BG).unwrap();
    for offset in [0.0f32, 37.0, 74.0] {
        frame.render(&cards_view(&theme, offset, 42, true)).unwrap();
        // The fixed header may either fall back or be repainted
        // through damage over the blit; either way the result
        // must be pixel-identical to a fresh full render.
        assert_matches(
            &frame,
            &reference(&theme, offset, 42, true, 1.0),
            "fixed header",
        );
    }
}

#[test]
fn mixed_scroll_and_content_change_falls_back() {
    let theme = MaterialTheme::light();
    let mut frame = Frame::new(W, H, BG).unwrap();
    for (offset, pct) in [(0.0f32, 42u32), (37.0, 43), (74.0, 43)] {
        frame
            .render(&cards_view(&theme, offset, pct, false))
            .unwrap();
        assert_matches(
            &frame,
            &reference(&theme, offset, pct, false, 1.0),
            "mixed update",
        );
    }
}

#[test]
fn resize_and_density_gate_blit() {
    let theme = MaterialTheme::light();
    // Density 1.25: logical dy 40 -> device 50 (eligible),
    // dy 37 -> device 46.25 (ineligible).
    let (mut frame50, mut frame_frac) =
        (Frame::new(W, H, BG).unwrap(), Frame::new(W, H, BG).unwrap());
    frame50.resize_with_density_f32(W, H, 1.25).unwrap();
    frame_frac.resize_with_density_f32(W, H, 1.25).unwrap();
    for (frame, offsets, expect_blit, label) in [
        (&mut frame50, [0.0f32, 40.0, 80.0], true, "density-integral"),
        (
            &mut frame_frac,
            [0.0f32, 37.0, 74.0],
            false,
            "density-fractional",
        ),
    ] {
        for (step, offset) in offsets.into_iter().enumerate() {
            frame
                .render(&cards_view(&theme, offset, 42, false))
                .unwrap();
            if step > 0 {
                assert_eq!(
                    frame.frame_stats().scroll_blit,
                    expect_blit,
                    "{label} step {step}"
                );
            }
            assert_matches(frame, &reference(&theme, offset, 42, false, 1.25), label);
        }
    }
    // Resize between frames invalidates the retained list.
    let mut frame = Frame::new(W, H, BG).unwrap();
    frame.render(&cards_view(&theme, 0.0, 42, false)).unwrap();
    frame.resize_with_density_f32(W + 1, H, 1.0).unwrap();
    frame.render(&cards_view(&theme, 37.0, 42, false)).unwrap();
    assert!(!frame.frame_stats().scroll_blit, "resize must fall back");
}

struct FillsScene {
    offset: f32,
}
impl CustomPaint for FillsScene {
    fn measure(&self) -> (usize, usize) {
        (W, H)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        canvas.translate(kairux::Vector::new(0.0, -self.offset));
        for i in 0..12 {
            let y = 16.0 + i as f32 * 104.0;
            canvas.draw_rounded_rect(
                Rect::new(16.0, y, 448.0, 92.0),
                16.0,
                &Paint::solid(Color(252, 252, 252)),
            );
        }
    }
}

#[test]
fn custom_paint_fills_blit_when_commands_match() {
    // CustomPaint output is verified at the command level
    // (previous list retained), which supersedes the
    // fingerprint blindness that blocks ordinary partial
    // replay for custom content: identical shifted commands
    // blit exactly, changed commands damage-repaint exactly.
    let mut frame = Frame::new(W, H, BG).unwrap();
    for (step, offset) in [0.0f32, 37.0, 74.0].into_iter().enumerate() {
        let view = Custom::from_paint(FillsScene { offset }).build();
        frame.render(&view).unwrap();
        if step > 0 {
            assert!(
                frame.frame_stats().scroll_blit,
                "identical custom fills should blit (offset {offset})"
            );
        }
        let mut reference = Frame::new(W, H, BG).unwrap();
        reference.render(&view).unwrap();
        assert_matches(&frame, &reference, "custom paint blit");
    }
    let _ = Container::new();
}
