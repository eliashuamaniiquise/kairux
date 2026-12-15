//! Golden-frame tests (TST-06, M09.5): CPU-rendered
//! scenes compared byte-exactly (tolerance 0, budget 0)
//! against committed PPM references.
//!
//! References are regenerated ONLY by the ignored
//! `generate_golden_fixtures` test; review the binary
//! diff before committing regenerated fixtures. Ordinary
//! runs never write reference files.

#[path = "common/mod.rs"]
mod common;

use common::{assert_golden, golden_path, write_frame_ppm};
use kairux::app::Application;
use kairux::material::MaterialTheme;
use kairux::runtime::Runtime;
use kairux::widgets::{
    BuildContext, Button, Column, Custom, Dialog, DialogAction, Text, WidgetKey, overlay_host,
};
use kairux::{
    BackendPreference, Brush, Color, CustomPaint, FontFamily, Frame, Paint, PaintSink, Path, Point,
    Rect, Vector, View, Widget,
};

struct VectorScene;
impl CustomPaint for VectorScene {
    fn measure(&self) -> (usize, usize) {
        (240, 160)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        canvas.draw_rect(
            Rect::new(8.0, 8.0, 96.0, 64.0),
            &Paint {
                brush: Brush::LinearGradient {
                    from: Point::new(8.0, 8.0),
                    to: Point::new(104.0, 72.0),
                    top: Color(220, 60, 40),
                    bottom: Color(40, 80, 220),
                },
                ..Paint::default()
            },
        );
        canvas.draw_rounded_rect(
            Rect::new(120.0, 16.0, 88.0, 56.0),
            12.0,
            &Paint::solid(Color(20, 180, 90)),
        );
        canvas.draw_circle(
            Point::new(56.0, 116.0),
            24.0,
            &Paint::solid(Color(240, 190, 30)),
        );
        canvas.draw_line(
            Point::new(96.0, 136.0),
            Point::new(216.0, 96.0),
            &Paint::solid(Color(30, 30, 30)),
        );
        let mut triangle = Path::new();
        triangle.move_to(Point::new(150.0, 140.0));
        triangle.line_to(Point::new(196.0, 140.0));
        triangle.line_to(Point::new(173.0, 96.0));
        triangle.close();
        canvas.draw_path(&triangle, &Paint::solid(Color(150, 60, 180)));
    }
}

struct TransformClipScene;
impl CustomPaint for TransformClipScene {
    fn measure(&self) -> (usize, usize) {
        (240, 160)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        canvas.save();
        canvas.translate(Vector::new(84.0, 80.0));
        canvas.rotate(0.6);
        canvas.clip_rect(Rect::new(-44.0, -32.0, 88.0, 64.0));
        canvas.draw_rect(
            Rect::new(-90.0, -90.0, 180.0, 180.0),
            &Paint::solid(Color(210, 70, 60)),
        );
        canvas.restore();
        canvas.save();
        canvas.translate(Vector::new(176.0, 80.0));
        canvas.scale(1.4, 0.7);
        canvas.draw_circle(
            Point::new(0.0, 0.0),
            30.0,
            &Paint::solid(Color(40, 120, 230)),
        );
        canvas.restore();
    }
}

fn cpu_frame(width: usize, height: usize, background: Color, view: &View) -> Frame {
    let mut frame =
        Frame::with_backend_preference(width, height, background, BackendPreference::Cpu)
            .expect("CPU frame");
    frame.render(view).expect("CPU render");
    frame
}

fn layout_text_view() -> View {
    Column::new()
        .spacing(6)
        .child(
            Text::new("Golden heading")
                .size(20.0)
                .font_family(FontFamily::Roboto)
                .color(Color(18, 24, 30)),
        )
        .child(
            Text::new("Body text 0123456789")
                .size(14.0)
                .font_family(FontFamily::Roboto)
                .color(Color(40, 40, 40)),
        )
        .child(
            Text::new("Second line: layout + text")
                .size(14.0)
                .font_family(FontFamily::Roboto)
                .color(Color(90, 30, 120)),
        )
        .build()
}

#[derive(Default)]
struct OverlayGoldenState {
    dialog_open: bool,
}

struct OverlayGoldenApp;

impl Application for OverlayGoldenApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        ctx.set_theme(theme.clone());
        let viewport = ctx.viewport();
        let key = WidgetKey::new("golden-overlay", "state");
        let dialog_open = ctx
            .state::<OverlayGoldenState>(&key, || OverlayGoldenState { dialog_open: true })
            .dialog_open;
        let base = Column::new()
            .spacing(4)
            .child(Text::new("Golden base").color(theme.colors.on_surface))
            .child(Button::new("Open").id(kairux::ButtonId(1)))
            .build();
        let views = if dialog_open {
            vec![
                Dialog::new()
                    .title("Golden dialog")
                    .content(
                        Text::new("Overlay body text.")
                            .color(theme.colors.on_surface)
                            .build(),
                    )
                    .actions(vec![DialogAction::new("OK", kairux::ButtonId(2))])
                    .themed_with(theme)
                    .overlay(ctx),
            ]
        } else {
            Vec::new()
        };
        overlay_host(base, &viewport, views, kairux::ButtonId(3))
    }
}

fn overlay_frame() -> Runtime<OverlayGoldenApp> {
    let mut runtime =
        Runtime::new(common::config(320, 240), OverlayGoldenApp).expect("overlay runtime");
    runtime.render().expect("overlay render");
    runtime
}

#[test]
fn golden_layout_text() {
    let frame = cpu_frame(240, 160, Color(248, 248, 240), &layout_text_view());
    let report = assert_golden(&frame, &golden_path("layout_text.ppm"), 0, 0);
    assert_eq!(report.differing_pixels, 0);
}

#[test]
fn golden_vector_primitives() {
    let view = Custom::from_paint(VectorScene).build();
    let frame = cpu_frame(240, 160, Color(10, 10, 10), &view);
    let report = assert_golden(&frame, &golden_path("vector.ppm"), 0, 0);
    assert_eq!(report.differing_pixels, 0);
}

#[test]
fn golden_transform_and_clip() {
    let view = Custom::from_paint(TransformClipScene).build();
    let frame = cpu_frame(240, 160, Color(12, 12, 16), &view);
    let report = assert_golden(&frame, &golden_path("transform_clip.ppm"), 0, 0);
    assert_eq!(report.differing_pixels, 0);
}

#[test]
fn golden_overlay_dialog() {
    let runtime = overlay_frame();
    let report = assert_golden(runtime.frame(), &golden_path("overlay.ppm"), 0, 0);
    assert_eq!(report.differing_pixels, 0);
}

/// Explicit, reviewable reference regeneration. Never run
/// implicitly: `cargo test --test golden generate_golden_fixtures -- --ignored`
#[test]
#[ignore = "explicit golden regeneration: review the diff before committing"]
fn generate_golden_fixtures() {
    let layout = cpu_frame(240, 160, Color(248, 248, 240), &layout_text_view());
    write_frame_ppm(&layout, &golden_path("layout_text.ppm")).expect("write layout golden");

    let vector = cpu_frame(
        240,
        160,
        Color(10, 10, 10),
        &Custom::from_paint(VectorScene).build(),
    );
    write_frame_ppm(&vector, &golden_path("vector.ppm")).expect("write vector golden");

    let clipped = cpu_frame(
        240,
        160,
        Color(12, 12, 16),
        &Custom::from_paint(TransformClipScene).build(),
    );
    write_frame_ppm(&clipped, &golden_path("transform_clip.ppm"))
        .expect("write transform/clip golden");

    let overlay = overlay_frame();
    write_frame_ppm(overlay.frame(), &golden_path("overlay.ppm")).expect("write overlay golden");
}
