//! KPA-II.5 primitive fast paths: axis-aligned straight
//! strokes (butt/square caps) must be pixel-identical to the
//! equivalent filled rectangles; round caps, diagonals and
//! zero-length segments keep the general stroke path.
//! Circles/ellipses deliberately stay on the general path
//! (an analytic route would change antialiasing coverage).

#[path = "common/mod.rs"]
mod common;

use kairux::widgets::{Custom, Widget};
use kairux::{
    BackendPreference, Color, CustomPaint, Frame, Paint, PaintSink, PaintStyle, Point, Rect,
    StrokeCap, Vector,
};

const BG: Color = Color(244, 244, 248);

struct LineScene {
    from: Point,
    to: Point,
    width: f32,
    cap: StrokeCap,
    opacity: u8,
    translate: (f32, f32),
    clip: Option<Rect>,
}

impl Default for LineScene {
    fn default() -> Self {
        Self {
            from: Point::new(20.0, 40.0),
            to: Point::new(200.0, 40.0),
            width: 4.0,
            cap: StrokeCap::Butt,
            opacity: 255,
            translate: (0.0, 0.0),
            clip: None,
        }
    }
}

impl CustomPaint for LineScene {
    fn measure(&self) -> (usize, usize) {
        (480, 800)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        canvas.translate(Vector::new(self.translate.0, self.translate.1));
        if let Some(clip) = self.clip {
            canvas.clip_rect(clip);
        }
        canvas.draw_line(
            self.from,
            self.to,
            &Paint {
                style: PaintStyle::Stroke,
                stroke_width: self.width,
                cap: self.cap,
                opacity: self.opacity,
                ..Paint::solid(Color(30, 30, 30))
            },
        );
    }
}

struct RectScene {
    rect: Rect,
    opacity: u8,
    clip: Option<Rect>,
}
impl CustomPaint for RectScene {
    fn measure(&self) -> (usize, usize) {
        (480, 800)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        if let Some(clip) = self.clip {
            canvas.clip_rect(clip);
        }
        canvas.draw_rect(
            self.rect,
            &Paint {
                opacity: self.opacity,
                ..Paint::solid(Color(30, 30, 30))
            },
        );
    }
}

fn render(view: &kairux::View) -> Frame {
    let mut frame =
        Frame::with_backend_preference(480, 800, BG, BackendPreference::Cpu).unwrap();
    frame.render(view).unwrap();
    frame
}

fn assert_identical(a: &Frame, b: &Frame, label: &str) {
    let (mut diff, mut maxd) = (0usize, 0u8);
    for (x, y) in a.pixels().iter().zip(b.pixels().iter()) {
        if x != y {
            diff += 1;
            for d in [x.0.abs_diff(y.0), x.1.abs_diff(y.1), x.2.abs_diff(y.2)] {
                maxd = maxd.max(d);
            }
        }
    }
    assert_eq!((diff, maxd), (0, 0), "{label}");
}

fn coverage(frame: &Frame) -> usize {
    frame.pixels().iter().filter(|p| **p != BG).count()
}

fn expected_rect(scene: &LineScene) -> Rect {
    let half = scene.width / 2.0;
    let extend = if scene.cap == StrokeCap::Square { half } else { 0.0 };
    if scene.from.y == scene.to.y {
        Rect::new(
            scene.from.x.min(scene.to.x) - extend,
            scene.from.y - half,
            (scene.to.x - scene.from.x).abs() + 2.0 * extend,
            scene.width,
        )
    } else {
        Rect::new(
            scene.from.x - half,
            scene.from.y.min(scene.to.y) - extend,
            scene.width,
            (scene.to.y - scene.from.y).abs() + 2.0 * extend,
        )
    }
}

#[test]
fn axis_aligned_strokes_match_rect_fills() {
    for (label, scene) in [
        (
            "H int w4 butt",
            LineScene {
                width: 4.0,
                ..Default::default()
            },
        ),
        (
            "H int w3 butt",
            LineScene {
                width: 3.0,
                ..Default::default()
            },
        ),
        (
            "H frac w3 butt",
            LineScene {
                from: Point::new(20.0, 40.25),
                to: Point::new(200.0, 40.25),
                width: 3.0,
                ..Default::default()
            },
        ),
        (
            "V int w4 butt",
            LineScene {
                from: Point::new(60.0, 20.0),
                to: Point::new(60.0, 200.0),
                width: 4.0,
                ..Default::default()
            },
        ),
        (
            "H w4 square",
            LineScene {
                width: 4.0,
                cap: StrokeCap::Square,
                ..Default::default()
            },
        ),
        (
            "H w3 square frac",
            LineScene {
                from: Point::new(20.5, 40.5),
                to: Point::new(200.5, 40.5),
                width: 3.0,
                cap: StrokeCap::Square,
                ..Default::default()
            },
        ),
        (
            "H translucent",
            LineScene {
                opacity: 128,
                ..Default::default()
            },
        ),
        (
            "H reversed direction",
            LineScene {
                from: Point::new(200.0, 40.0),
                to: Point::new(20.0, 40.0),
                width: 4.0,
                ..Default::default()
            },
        ),
    ] {
        let line = render(&Custom::from_paint(scene.clone_for_test()).build());
        let rect_scene = RectScene {
            rect: expected_rect(&scene),
            opacity: scene.opacity,
            clip: None,
        };
        let rect = render(&Custom::from_paint(rect_scene).build());
        assert_identical(&line, &rect, label);
    }
}

impl LineScene {
    fn clone_for_test(&self) -> Self {
        Self {
            from: self.from,
            to: self.to,
            width: self.width,
            cap: self.cap,
            opacity: self.opacity,
            translate: self.translate,
            clip: self.clip,
        }
    }
}

#[test]
fn translated_and_clipped_strokes_match() {
    // Translated canvas: line under integral translation must
    // match the baked rect at the translated position.
    let scene = LineScene {
        translate: (37.0, 10.0),
        ..Default::default()
    };
    let line = render(&Custom::from_paint(scene.clone_for_test()).build());
    let mut baked = expected_rect(&scene);
    baked.x += 37.0;
    baked.y += 10.0;
    let rect = render(
        &Custom::from_paint(RectScene {
            rect: baked,
            opacity: 255,
            clip: None,
        })
        .build(),
    );
    assert_identical(&line, &rect, "translated stroke");

    // Clipped stroke vs clipped rect.
    let clip = Rect::new(100.0, 0.0, 60.0, 800.0);
    let scene = LineScene {
        clip: Some(clip),
        ..Default::default()
    };
    let line = render(&Custom::from_paint(scene.clone_for_test()).build());
    let rect = render(
        &Custom::from_paint(RectScene {
            rect: expected_rect(&scene),
            opacity: 255,
            clip: Some(clip),
        })
        .build(),
    );
    assert_identical(&line, &rect, "clipped stroke");
}

#[test]
fn round_caps_diagonals_and_zero_length_keep_general_path() {
    // Round cap differs from the butt rectangle (fallback path).
    let round = LineScene {
        cap: StrokeCap::Round,
        ..Default::default()
    };
    let round_frame = render(&Custom::from_paint(round.clone_for_test()).build());
    let butt = render(
        &Custom::from_paint(RectScene {
            rect: expected_rect(&LineScene::default()),
            opacity: 255,
            clip: None,
        })
        .build(),
    );
    assert!(
        round_frame.pixels() != butt.pixels(),
        "round caps must not take the rect route"
    );
    assert!(coverage(&round_frame) > 0);

    // Diagonal stroke renders deterministically.
    let diag = LineScene {
        from: Point::new(20.0, 20.0),
        to: Point::new(200.0, 180.0),
        width: 3.0,
        ..Default::default()
    };
    let d1 = render(&Custom::from_paint(diag.clone_for_test()).build());
    let d2 = render(&Custom::from_paint(diag.clone_for_test()).build());
    assert_identical(&d1, &d2, "diagonal deterministic");
    assert!(coverage(&d1) > 0);

    // Zero-length butt segment paints nothing (general path).
    let zero = LineScene {
        from: Point::new(100.0, 100.0),
        to: Point::new(100.0, 100.0),
        ..Default::default()
    };
    let z = render(&Custom::from_paint(zero.clone_for_test()).build());
    assert_eq!(coverage(&z), 0, "zero-length butt stroke is empty");
}

struct CircleScene {
    ellipse: bool,
}
impl CustomPaint for CircleScene {
    fn measure(&self) -> (usize, usize) {
        (480, 800)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        for i in 0..20 {
            let x = 30.0 + (i % 5) as f32 * 90.0;
            let y = 40.0 + (i / 5) as f32 * 90.0;
            if self.ellipse {
                canvas.draw_ellipse(
                    Point::new(x, y),
                    30.0,
                    14.0,
                    &Paint::solid(Color(40, 110, 220)),
                );
            } else {
                canvas.draw_circle(
                    Point::new(x, y),
                    20.0,
                    &Paint::solid(Color(40, 110, 220)),
                );
            }
        }
    }
}

#[test]
fn circles_and_ellipses_stay_on_general_path() {
    for ellipse in [false, true] {
        let a = render(&Custom::from_paint(CircleScene { ellipse }).build());
        let b = render(&Custom::from_paint(CircleScene { ellipse }).build());
        assert_identical(&a, &b, "circle/ellipse deterministic");
        assert!(coverage(&a) > 1000, "general path still renders");
    }
}
