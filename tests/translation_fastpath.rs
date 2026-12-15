//! R06.2 integer-translation fast path: canvas fills under a
//! pure integral translation must be pixel-identical to the
//! identity fast path at the translated position (A == B by
//! construction). Fractional/scaled/rotated transforms keep
//! the general path; their output differs from A at edges
//! (span AA vs tessellation AA), which is documented here
//! instead of being hidden by relaxed tolerances.

#[path = "common/mod.rs"]
mod common;

use kairux::widgets::{Custom, Widget};
use kairux::{
    BackendPreference, Brush, Color, CustomPaint, Frame, Paint, PaintSink, PaintStyle, Point, Rect,
    Vector,
};

const BG: Color = Color(244, 244, 248);

struct RectScene {
    tx: f32,
    ty: f32,
    nested: bool,
    clip: bool,
    radius: f32,
    gradient: bool,
    opacity: u8,
    stroke: bool,
}

impl Default for RectScene {
    fn default() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            nested: false,
            clip: false,
            radius: 12.0,
            gradient: false,
            opacity: 255,
            stroke: false,
        }
    }
}

impl CustomPaint for RectScene {
    fn measure(&self) -> (usize, usize) {
        (480, 800)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        if self.nested {
            canvas.translate(Vector::new(self.tx * 0.5, self.ty * 0.5));
            canvas.translate(Vector::new(self.tx * 0.5, self.ty * 0.5));
        } else {
            canvas.translate(Vector::new(self.tx, self.ty));
        }
        if self.clip {
            // Device-space clip left edge at translation + 21.
            canvas.clip_rect(Rect::new(21.0, 30.0, 60.0, 80.0));
        }
        let paint = if self.gradient {
            Paint {
                brush: Brush::LinearGradient {
                    from: Point::new(16.0, 40.0),
                    to: Point::new(16.0, 100.0),
                    top: Color(220, 60, 40),
                    bottom: Color(40, 80, 220),
                },
                opacity: self.opacity,
                ..Paint::default()
            }
        } else if self.stroke {
            Paint {
                style: PaintStyle::Stroke,
                stroke_width: 3.0,
                opacity: self.opacity,
                ..Paint::solid(Color(30, 30, 30))
            }
        } else {
            Paint {
                opacity: self.opacity,
                ..Paint::solid(Color(40, 120, 220))
            }
        };
        canvas.draw_rounded_rect(Rect::new(16.0, 40.0, 120.0, 60.0), self.radius, &paint);
    }
}

fn render_scene(scene: RectScene, density: f32) -> Frame {
    let mut frame =
        Frame::with_backend_preference(480, 800, BG, BackendPreference::Cpu).expect("CPU frame");
    if density != 1.0 {
        frame
            .resize_with_density_f32(480, 800, density)
            .expect("density resize");
    }
    frame
        .render(&Custom::from_paint(scene).build())
        .expect("render");
    frame
}

fn differing(a: &Frame, b: &Frame) -> (usize, u8) {
    assert_eq!(a.pixel_dimensions(), b.pixel_dimensions());
    let (mut count, mut max_delta) = (0usize, 0u8);
    for (pa, pb) in a.pixels().iter().zip(b.pixels().iter()) {
        if pa != pb {
            count += 1;
            for d in [
                pa.0.abs_diff(pb.0),
                pa.1.abs_diff(pb.1),
                pa.2.abs_diff(pb.2),
            ] {
                max_delta = max_delta.max(d);
            }
        }
    }
    (count, max_delta)
}

fn coverage(frame: &Frame) -> usize {
    frame.pixels().iter().filter(|p| **p != BG).count()
}

fn centroid_x(frame: &Frame) -> f64 {
    let (w, _) = frame.pixel_dimensions();
    let (mut sum, mut n) = (0u64, 0u64);
    for (i, p) in frame.pixels().iter().enumerate() {
        if *p != BG {
            sum += (i % w) as u64;
            n += 1;
        }
    }
    sum as f64 / n.max(1) as f64
}

#[test]
fn baked_translation_equals_translated_canvas() {
    // A: identity canvas, rect geometry written at final position.
    struct Baked;
    impl CustomPaint for Baked {
        fn measure(&self) -> (usize, usize) {
            (480, 800)
        }
        fn paint(&self, canvas: &mut dyn PaintSink) {
            canvas.draw_rounded_rect(
                Rect::new(53.0, 40.0, 120.0, 60.0),
                12.0,
                &Paint::solid(Color(40, 120, 220)),
            );
        }
    }
    let mut a = Frame::with_backend_preference(480, 800, BG, BackendPreference::Cpu).unwrap();
    a.render(&Custom::from_paint(Baked).build()).unwrap();
    // B: same rect under an integral canvas translation.
    let b = render_scene(
        RectScene {
            tx: 37.0,
            ..Default::default()
        },
        1.0,
    );
    assert_eq!(differing(&a, &b), (0, 0), "A (identity) == B (translated)");
}

#[test]
fn negative_and_nested_translations_are_exact() {
    struct BakedNeg;
    impl CustomPaint for BakedNeg {
        fn measure(&self) -> (usize, usize) {
            (480, 800)
        }
        fn paint(&self, canvas: &mut dyn PaintSink) {
            canvas.draw_rounded_rect(
                Rect::new(-14.0, 30.0, 120.0, 60.0),
                12.0,
                &Paint::solid(Color(40, 120, 220)),
            );
        }
    }
    let mut a = Frame::with_backend_preference(480, 800, BG, BackendPreference::Cpu).unwrap();
    a.render(&Custom::from_paint(BakedNeg).build()).unwrap();
    let b = render_scene(
        RectScene {
            tx: -30.0,
            ty: -10.0,
            ..Default::default()
        },
        1.0,
    );
    assert_eq!(differing(&a, &b), (0, 0), "negative translation exact");

    let nested = render_scene(
        RectScene {
            tx: 74.0,
            ty: 20.0,
            nested: true,
            ..Default::default()
        },
        1.0,
    );
    let straight = render_scene(
        RectScene {
            tx: 74.0,
            ty: 20.0,
            ..Default::default()
        },
        1.0,
    );
    assert_eq!(
        differing(&nested, &straight),
        (0, 0),
        "nested integral exact"
    );
}

#[test]
fn gradient_and_radii_translations_are_exact() {
    for (radius, gradient) in [(0.0, false), (28.0, false), (12.0, true)] {
        let b = render_scene(
            RectScene {
                tx: 37.0,
                radius,
                gradient,
                ..Default::default()
            },
            1.0,
        );
        struct Baked {
            radius: f32,
            gradient: bool,
        }
        impl CustomPaint for Baked {
            fn measure(&self) -> (usize, usize) {
                (480, 800)
            }
            fn paint(&self, canvas: &mut dyn PaintSink) {
                let paint = if self.gradient {
                    Paint {
                        brush: Brush::LinearGradient {
                            from: Point::new(53.0, 40.0),
                            to: Point::new(53.0, 100.0),
                            top: Color(220, 60, 40),
                            bottom: Color(40, 80, 220),
                        },
                        ..Paint::default()
                    }
                } else {
                    Paint::solid(Color(40, 120, 220))
                };
                canvas.draw_rounded_rect(Rect::new(53.0, 40.0, 120.0, 60.0), self.radius, &paint);
            }
        }
        let mut a = Frame::with_backend_preference(480, 800, BG, BackendPreference::Cpu).unwrap();
        a.render(&Custom::from_paint(Baked { radius, gradient }).build())
            .unwrap();
        assert_eq!(
            differing(&a, &b),
            (0, 0),
            "radius={radius} gradient={gradient} exact"
        );
    }
}

#[test]
fn fractional_density_translation_is_exact_in_logical_space() {
    let b = render_scene(
        RectScene {
            tx: 37.0,
            ..Default::default()
        },
        1.25,
    );
    struct Baked;
    impl CustomPaint for Baked {
        fn measure(&self) -> (usize, usize) {
            (480, 800)
        }
        fn paint(&self, canvas: &mut dyn PaintSink) {
            canvas.draw_rounded_rect(
                Rect::new(53.0, 40.0, 120.0, 60.0),
                12.0,
                &Paint::solid(Color(40, 120, 220)),
            );
        }
    }
    let mut a = Frame::with_backend_preference(480, 800, BG, BackendPreference::Cpu).unwrap();
    a.resize_with_density_f32(480, 800, 1.25).unwrap();
    a.render(&Custom::from_paint(Baked).build()).unwrap();
    assert_eq!(differing(&a, &b), (0, 0));
}

#[test]
fn fractional_translation_keeps_general_path_geometry() {
    let a = render_scene(
        RectScene {
            tx: 37.0,
            ..Default::default()
        },
        1.0,
    );
    let frac = render_scene(
        RectScene {
            tx: 37.5,
            ..Default::default()
        },
        1.0,
    );
    // Geometry must land half a pixel right of A (no rounding to
    // the fast path), with essentially the same coverage.
    let shift = centroid_x(&frac) - centroid_x(&a);
    assert!(
        (0.25..0.75).contains(&shift),
        "centroid shift {shift} should be ~0.5px"
    );
    let (ca, cf) = (coverage(&a), coverage(&frac));
    assert!(
        ca.abs_diff(cf) * 100 / ca < 3,
        "coverage preserved: {ca} vs {cf}"
    );
}

#[test]
fn clipping_under_translation_is_exact() {
    let b = render_scene(
        RectScene {
            tx: 37.0,
            clip: true,
            ..Default::default()
        },
        1.0,
    );
    struct BakedClip;
    impl CustomPaint for BakedClip {
        fn measure(&self) -> (usize, usize) {
            (480, 800)
        }
        fn paint(&self, canvas: &mut dyn PaintSink) {
            canvas.clip_rect(Rect::new(58.0, 30.0, 60.0, 80.0));
            canvas.draw_rounded_rect(
                Rect::new(53.0, 40.0, 120.0, 60.0),
                12.0,
                &Paint::solid(Color(40, 120, 220)),
            );
        }
    }
    let mut a = Frame::with_backend_preference(480, 800, BG, BackendPreference::Cpu).unwrap();
    a.render(&Custom::from_paint(BakedClip).build()).unwrap();
    assert_eq!(differing(&a, &b), (0, 0));
}

#[test]
fn scaled_and_opaque_fallbacks_preserve_geometry() {
    // Scale goes through the general path: coverage grows ~4x.
    struct Scaled;
    impl CustomPaint for Scaled {
        fn measure(&self) -> (usize, usize) {
            (480, 800)
        }
        fn paint(&self, canvas: &mut dyn PaintSink) {
            canvas.scale(2.0, 2.0);
            canvas.draw_rounded_rect(
                Rect::new(16.0, 40.0, 120.0, 60.0),
                12.0,
                &Paint::solid(Color(40, 120, 220)),
            );
        }
    }
    let mut scaled = Frame::with_backend_preference(480, 800, BG, BackendPreference::Cpu).unwrap();
    scaled.render(&Custom::from_paint(Scaled).build()).unwrap();
    let base = render_scene(RectScene::default(), 1.0);
    let (cs, cb) = (coverage(&scaled), coverage(&base));
    assert!(cs > cb * 3, "scaled coverage {cs} vs base {cb}");

    // Translucent fills keep the general path (existing guard).
    let translucent = render_scene(
        RectScene {
            tx: 37.0,
            opacity: 128,
            ..Default::default()
        },
        1.0,
    );
    assert!(coverage(&translucent) > 0, "translucent renders");
}

#[test]
fn extreme_translation_is_safe() {
    let frame = render_scene(
        RectScene {
            tx: 1.0e9,
            ..Default::default()
        },
        1.0,
    );
    assert_eq!(coverage(&frame), 0, "offscreen geometry paints nothing");
}
