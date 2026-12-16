//! Phase 07F: typed interpolation, curves, controller
//! progress/pause/cancel/reverse/repeat/seek with deterministic
//! elapsed durations, retarget-without-jump, identity and
//! release across rebuilds, navigation transition records,
//! modal barrier behaviour while an overlay closes, and
//! scheduler active/rest behaviour.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kairux::app::{AppConfig, Application};
use kairux::gallery::{GalleryApp, GalleryScreen};
use kairux::material::MaterialTheme;
use kairux::runtime::Runtime;
use kairux::widgets::{
    AnimatedContainer, AnimatedOpacity, AnimationController, AnimationSpec, BuildContext, Button,
    Column, Container, Curve, Interpolate, NavKind, Navigator, OverlayEntry, OverlayId,
    OverlayKind, OverlayStack, OverlayView, Repeat, SizedBox, StateStore, SwitchTransition, Text,
    Tween, Widget, WidgetKey, overlay_host_animated, sized_box, transition_pair,
};
use kairux::{ButtonId, Color, Frame, Point, Size, Transform2D, Vector, View};

fn config(width: usize, height: usize) -> AppConfig {
    format!("width = {width}\nheight = {height}\ntheme = light\nfont = roboto")
        .parse()
        .unwrap()
}

fn key(scope: &str, name: &str) -> WidgetKey {
    WidgetKey::new(scope, name)
}

fn click<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) {
    assert!(try_click(runtime, id), "button {id:?} not found");
}

fn try_click<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) -> bool {
    let (width, height) = runtime.dimensions();
    for y in 0..height {
        for x in 0..width {
            runtime.pointer_down(x, y);
            if runtime.pressed_button() == Some(id) {
                assert!(runtime.pointer_up(x, y), "click on {id:?}");
                runtime.render().unwrap();
                return true;
            }
        }
    }
    // Release whatever the scan left pressed (a barrier press
    // is a no-op for these test apps).
    runtime.pointer_up(width - 1, height - 1);
    false
}

#[test]
fn typed_interpolation_endpoints_midpoints_and_clamps() {
    assert_eq!(f32::lerp(2.0, 6.0, 0.0), 2.0);
    assert_eq!(f32::lerp(2.0, 6.0, 1.0), 6.0);
    assert_eq!(f32::lerp(2.0, 6.0, 0.25), 3.0);
    // Overshooting curves extrapolate for scalars.
    assert_eq!(f32::lerp(0.0, 10.0, 1.5), 15.0);

    assert_eq!(u8::lerp(0, 200, 0.5), 100);
    assert_eq!(u8::lerp(0, 255, 2.0), 255, "u8 clamps after extrapolation");
    assert_eq!(usize::lerp(10, 20, 0.5), 15);
    assert_eq!(usize::lerp(10, 20, -1.0), 0, "usize clamps at zero");

    // Colors: per-channel, clamped to [0,255].
    let mid = Color::lerp(Color(0, 100, 200), Color(200, 100, 0), 0.5);
    assert_eq!(mid, Color(100, 100, 100));
    assert_eq!(
        Color::lerp(Color(0, 0, 0), Color(255, 255, 255), 2.0),
        Color(255, 255, 255)
    );
    assert_eq!(
        Color::lerp(Color(10, 10, 10), Color(0, 0, 0), 2.0),
        Color(0, 0, 0)
    );

    assert_eq!(
        Point::lerp(Point::new(0.0, 10.0), Point::new(10.0, 30.0), 0.5),
        Point::new(5.0, 20.0)
    );
    assert_eq!(
        Size::lerp(
            Size {
                width: 10.0,
                height: 20.0
            },
            Size {
                width: 30.0,
                height: 60.0
            },
            0.25
        ),
        Size {
            width: 15.0,
            height: 30.0
        }
    );
    assert_eq!(
        Vector::lerp(Vector::new(0.0, 0.0), Vector::new(4.0, 8.0), 0.5),
        Vector::new(2.0, 4.0)
    );
    let t = Transform2D::lerp(
        Transform2D::IDENTITY,
        Transform2D::from_translation(10.0, 20.0),
        0.5,
    );
    assert_eq!(t, Transform2D::from_translation(5.0, 10.0));

    let tween = Tween::new(0.0f32, 100.0);
    assert!((tween.evaluate(0.3) - 30.0).abs() < 1e-4);
}

#[test]
fn curves_endpoints_monotonicity_and_spring_overshoot() {
    for curve in [
        Curve::Linear,
        Curve::EaseIn,
        Curve::EaseOut,
        Curve::EaseInOut,
        Curve::CubicBezier {
            x1: 0.2,
            y1: 0.9,
            x2: 0.35,
            y2: 1.2,
        },
    ] {
        assert!((curve.transform(0.0)).abs() < 1e-4, "{curve:?} at 0");
        assert!((curve.transform(1.0) - 1.0).abs() < 1e-3, "{curve:?} at 1");
    }
    assert_eq!(Curve::Linear.transform(0.37), 0.37);
    assert_eq!(Curve::Linear.transform(1.5), 1.0, "input is clamped");
    assert_eq!(
        Curve::Linear.transform(f32::NAN),
        0.0,
        "NaN input cleans to 0"
    );

    for curve in [Curve::EaseIn, Curve::EaseOut, Curve::EaseInOut] {
        let mut previous = curve.transform(0.0);
        for step in 1..=50 {
            let value = curve.transform(step as f32 / 50.0);
            assert!(value >= previous - 1e-6, "{curve:?} must be monotonic");
            previous = value;
        }
    }
    // EaseIn starts slow, EaseOut starts fast (material presets).
    assert!(Curve::EaseIn.transform(0.5) < 0.5);
    assert!(Curve::EaseOut.transform(0.5) > 0.5);

    let spring = Curve::spring(2.5, 0.45);
    assert!(spring.transform(0.0).abs() < 1e-6);
    let peak = (1..=200)
        .map(|i| spring.transform(i as f32 / 200.0))
        .fold(f32::MIN, f32::max);
    assert!(peak > 1.1, "underdamped spring overshoots (peak {peak})");
}

#[test]
fn spring_overdamped_response_is_analytic_and_distinct() {
    // MAT-10 probe: frequency 3, zeta 1.5, t = 0.1. The
    // former code returned the critically damped value
    // 0.561960 here; the true overdamped response is
    // 0.431323 (two-real-pole analytic solution).
    let overdamped = Curve::spring(3.0, 1.5);
    let critical = Curve::spring(3.0, 1.0);
    assert!((overdamped.transform(0.0)).abs() < 1e-6);
    let expected: [(f32, f32); 4] = [
        (0.01, 0.014799),
        (0.1, 0.431323),
        (0.5, 0.968007),
        (1.0, 0.999126),
    ];
    for (t, want) in expected {
        let got = overdamped.transform(t);
        assert!((got - want).abs() < 1e-5, "t={t}: got {got} want {want}");
    }
    // Slower than critical at every probe point, monotonic,
    // and never overshoots above 1.
    let mut previous = overdamped.transform(0.0);
    for step in 1..=200 {
        let t = step as f32 / 200.0;
        let value = overdamped.transform(t);
        assert!(value >= previous - 1e-6, "monotonic at {t}");
        assert!(value <= 1.0 + 1e-6, "no overshoot at {t}: {value}");
        if step % 20 == 0 {
            assert!(
                value < critical.transform(t) - 1e-4,
                "overdamped lags critical at {t}"
            );
        }
        previous = value;
    }
    // Continuity across the critical point: zeta = 1.001
    // must sit within a hair of the critical response (and
    // just below the underdamped zeta = 0.999 side).
    let near = Curve::spring(3.0, 1.001).transform(0.1);
    let at = critical.transform(0.1);
    assert!((at - near).abs() < 2e-3, "critical {at} vs near {near}");
    // The documented clamp still applies above 1.5.
    assert_eq!(
        Curve::spring(3.0, 99.0).transform(0.37),
        overdamped.transform(0.37)
    );
    assert_eq!(
        Curve::spring(3.0, 1.5).transform(0.37),
        overdamped.transform(0.37)
    );
}

#[test]
fn controller_progress_is_frame_rate_independent() {
    let spec = AnimationSpec::new(Duration::from_millis(1000), Curve::Linear);
    let coarse = AnimationController::new(spec);
    coarse.play();
    assert!(coarse.advance(Duration::from_millis(500)));
    assert_eq!(coarse.progress(), 0.5);

    let fine = AnimationController::new(spec);
    fine.play();
    for _ in 0..10 {
        assert!(fine.advance(Duration::from_millis(50)));
    }
    assert!((fine.progress() - coarse.progress()).abs() < 1e-9);
    assert_eq!(fine.status(), kairux::AnimStatus::Playing);

    // One long step completes exactly at the end.
    assert!(coarse.advance(Duration::from_millis(999)));
    assert_eq!(coarse.status(), kairux::AnimStatus::Completed);
    assert_eq!(coarse.progress(), 1.0);
    assert!(
        !coarse.advance(Duration::from_millis(16)),
        "completed: no change"
    );
}

#[test]
fn controller_pause_resume_stop_reset_seek_and_cancel() {
    let spec = AnimationSpec::new(Duration::from_millis(1000), Curve::Linear);
    let controller = AnimationController::new(spec);
    controller.play();
    controller.advance(Duration::from_millis(250));
    assert_eq!(controller.progress(), 0.25);

    controller.pause();
    assert_eq!(controller.status(), kairux::AnimStatus::Paused);
    assert!(!controller.advance(Duration::from_millis(250)));
    assert_eq!(controller.progress(), 0.25, "paused: time does not move it");

    controller.resume();
    controller.advance(Duration::from_millis(250));
    assert_eq!(controller.progress(), 0.5);

    controller.seek(0.8);
    assert_eq!(controller.progress(), 0.8);
    controller.seek(2.0);
    assert_eq!(controller.progress(), 1.0, "seek clamps");
    controller.seek(0.3);

    controller.stop();
    assert_eq!(controller.status(), kairux::AnimStatus::Stopped);
    assert!(!controller.advance(Duration::from_millis(100)));

    controller.reset();
    assert_eq!(controller.progress(), 0.0);
    assert_eq!(controller.status(), kairux::AnimStatus::Stopped);

    controller.play();
    controller.advance(Duration::from_millis(100));
    controller.cancel();
    assert_eq!(controller.status(), kairux::AnimStatus::Cancelled);
    assert!(!controller.advance(Duration::from_millis(500)));
    // Play after cancel restarts from the beginning.
    controller.play();
    assert_eq!(controller.progress(), 0.0);
    assert_eq!(controller.status(), kairux::AnimStatus::Playing);
}

#[test]
fn controller_reverse_repeat_modes_and_value() {
    let spec = AnimationSpec::new(Duration::from_millis(1000), Curve::Linear);
    let controller = AnimationController::new(spec);
    controller.play();
    controller.seek(0.8);
    controller.reverse();
    assert_eq!(controller.direction(), -1);
    controller.advance(Duration::from_millis(300));
    assert!((controller.progress() - 0.5).abs() < 1e-9);
    controller.reverse();
    assert_eq!(controller.direction(), 1);
    controller.advance(Duration::from_millis(600));
    assert_eq!(controller.status(), kairux::AnimStatus::Completed);

    // value() interpolates through the curve without deadlock.
    let eased = AnimationController::new(AnimationSpec::new(
        Duration::from_millis(1000),
        Curve::EaseOut,
    ));
    eased.seek(0.5);
    let v = eased.value(&Tween::new(0.0f32, 100.0));
    assert!(v > 50.0 && v < 100.0, "EaseOut at .5 is past halfway: {v}");

    let looping = AnimationController::new(AnimationSpec::repeating(
        Duration::from_millis(1000),
        Curve::Linear,
        Repeat::Loop,
    ));
    looping.play();
    looping.advance(Duration::from_millis(1500));
    assert!((looping.progress() - 0.5).abs() < 1e-9);
    assert_eq!(looping.status(), kairux::AnimStatus::Playing);

    let pingpong = AnimationController::new(AnimationSpec::repeating(
        Duration::from_millis(1000),
        Curve::Linear,
        Repeat::PingPong,
    ));
    pingpong.play();
    pingpong.advance(Duration::from_millis(1500));
    assert!((pingpong.progress() - 0.5).abs() < 1e-9);
    assert_eq!(pingpong.direction(), -1);
    pingpong.advance(Duration::from_millis(1000));
    assert!((pingpong.progress() - 0.5).abs() < 1e-9);
    assert_eq!(pingpong.direction(), 1);

    let twice = AnimationController::new(AnimationSpec::repeating(
        Duration::from_millis(1000),
        Curve::Linear,
        Repeat::Times(2),
    ));
    twice.play();
    twice.advance(Duration::from_millis(1500));
    assert_eq!(twice.status(), kairux::AnimStatus::Playing);
    assert!((twice.progress() - 0.5).abs() < 1e-9);
    twice.advance(Duration::from_millis(600));
    assert_eq!(twice.status(), kairux::AnimStatus::Completed);
    assert_eq!(twice.progress(), 1.0);

    // Zero duration completes on the first advance.
    let instant = AnimationController::new(AnimationSpec::new(Duration::ZERO, Curve::Linear));
    instant.play();
    assert!(instant.advance(Duration::from_millis(16)));
    assert_eq!(instant.status(), kairux::AnimStatus::Completed);
}

#[test]
fn pingpong_multi_cycle_advance_matches_audit_probe() {
    // MAT-09 probe (duration 100 ms): the former single
    // reflection landed both of these at progress 0.0.
    let spec =
        AnimationSpec::repeating(Duration::from_millis(100), Curve::Linear, Repeat::PingPong);
    let ahead = AnimationController::new(spec);
    ahead.play();
    ahead.advance(Duration::from_millis(350));
    assert!(
        (ahead.progress() - 0.5).abs() < 1e-9,
        "{}",
        ahead.progress()
    );
    assert_eq!(ahead.direction(), -1);

    let wrapped = AnimationController::new(spec);
    wrapped.play();
    wrapped.advance(Duration::from_millis(210));
    assert!(
        (wrapped.progress() - 0.1).abs() < 1e-9,
        "{}",
        wrapped.progress()
    );
    assert_eq!(wrapped.direction(), 1);
}

fn periodic_controller(repeat: Repeat, start: f32, forward: bool) -> AnimationController {
    let controller = AnimationController::new(AnimationSpec::repeating(
        Duration::from_millis(100),
        Curve::Linear,
        repeat,
    ));
    controller.play();
    controller.seek(start);
    if !forward {
        controller.reverse();
    }
    controller
}

#[test]
fn periodic_single_advance_equals_many_small_steps() {
    // KMF.6A contract: one long advance must land exactly
    // where many frame-sized advances land, for every
    // periodic mode, start seam and direction.
    let total_ms = 1_234u64;
    for repeat in [
        Repeat::Loop,
        Repeat::PingPong,
        Repeat::Times(5),
        Repeat::Times(2),
        Repeat::Once,
    ] {
        for (start, forward) in [
            (0.0f32, true),
            (0.3, true),
            (0.9, true),
            (0.9, false),
            (0.2, false),
            (0.0, false),
        ] {
            let coarse = periodic_controller(repeat, start, forward);
            coarse.advance(Duration::from_millis(total_ms));

            let fine = periodic_controller(repeat, start, forward);
            let mut remaining = total_ms;
            while remaining > 0 {
                let step = remaining.min(7);
                fine.advance(Duration::from_millis(step));
                remaining -= step;
            }
            assert_eq!(
                coarse.status(),
                fine.status(),
                "{repeat:?} start={start} forward={forward}: status"
            );
            assert!(
                (coarse.progress() - fine.progress()).abs() < 1e-9,
                "{repeat:?} start={start} forward={forward}: coarse {} fine {}",
                coarse.progress(),
                fine.progress()
            );
            assert_eq!(
                coarse.direction(),
                fine.direction(),
                "{repeat:?} start={start} forward={forward}: direction"
            );
        }
    }
}

#[test]
fn periodic_huge_elapsed_is_exact() {
    // 2 ms duration and ~2e9 ms elapsed is ~1e9 cycles: the
    // modular reduction must return instantly with the exact
    // phase (an iterative fold would need ~1e9 iterations).
    let huge = Duration::from_millis(2_000_000_001);
    for repeat in [Repeat::Loop, Repeat::PingPong] {
        let controller = AnimationController::new(AnimationSpec::repeating(
            Duration::from_millis(2),
            Curve::Linear,
            repeat,
        ));
        controller.play();
        controller.advance(huge);
        assert!((controller.progress() - 0.5).abs() < 1e-9, "{repeat:?}");
        assert_eq!(controller.status(), kairux::AnimStatus::Playing);
    }
    let pingpong = AnimationController::new(AnimationSpec::repeating(
        Duration::from_millis(2),
        Curve::Linear,
        Repeat::PingPong,
    ));
    pingpong.play();
    pingpong.advance(huge);
    assert_eq!(
        pingpong.direction(),
        1,
        "even half-cycle count faces forward"
    );

    let times = AnimationController::new(AnimationSpec::repeating(
        Duration::from_millis(2),
        Curve::Linear,
        Repeat::Times(3),
    ));
    times.play();
    times.advance(huge);
    assert_eq!(times.status(), kairux::AnimStatus::Completed);
    assert_eq!(times.progress(), 1.0);

    // Backward Times completes at the near end (0), not 1.
    let backward = AnimationController::new(AnimationSpec::repeating(
        Duration::from_millis(100),
        Curve::Linear,
        Repeat::Times(2),
    ));
    backward.play();
    backward.seek(0.9);
    backward.reverse();
    backward.advance(Duration::from_millis(250));
    assert_eq!(backward.status(), kairux::AnimStatus::Completed);
    assert_eq!(backward.progress(), 0.0);
}

#[test]
fn repeat_times_completes_under_per_build_configure() {
    // RT-09 (M00.1): claiming a controller in a build calls
    // configure(same spec) every frame; that used to reset
    // cycles_left each time, so Times(n) never completed.
    let spec =
        AnimationSpec::repeating(Duration::from_millis(1000), Curve::Linear, Repeat::Times(2));
    let controller = AnimationController::new(spec);
    controller.play();
    for _ in 0..40 {
        controller.configure(spec);
        controller.advance(Duration::from_millis(100));
        if controller.status() == kairux::AnimStatus::Completed {
            break;
        }
    }
    assert_eq!(controller.status(), kairux::AnimStatus::Completed);
    assert_eq!(controller.progress(), 1.0);
}

#[derive(Clone, Debug, PartialEq)]
enum Screen {
    Root,
    Detail,
    Settings,
}

#[test]
fn navigator_records_transitions_and_overwrites_consecutively() {
    let mut nav = Navigator::<Screen>::new(Screen::Root);
    assert_eq!(nav.take_transition(), None);

    nav.push(Screen::Detail);
    let transition = nav.take_transition().expect("push recorded");
    assert_eq!(transition.kind, NavKind::Push);
    assert_eq!(transition.from, Screen::Root);
    assert_eq!(transition.to, Screen::Detail);
    assert_eq!(nav.take_transition(), None, "take clears the record");

    nav.replace(Screen::Settings);
    let transition = nav.take_transition().unwrap();
    assert_eq!(transition.kind, NavKind::Replace);
    assert_eq!(transition.from, Screen::Detail);
    assert_eq!(transition.to, Screen::Settings);

    // Consecutive operations: only the latest survives.
    nav.push(Screen::Detail);
    nav.pop();
    let transition = nav.take_transition().unwrap();
    assert_eq!(transition.kind, NavKind::Pop);
    assert_eq!(transition.from, Screen::Detail);
    assert_eq!(transition.to, Screen::Settings);

    nav.pop_to_root();
    let transition = nav.take_transition().unwrap();
    assert_eq!(transition.kind, NavKind::Pop);
    assert_eq!(transition.to, Screen::Root);

    // At the root nothing is recorded.
    assert_eq!(nav.pop(), None);
    assert_eq!(nav.take_transition(), None);
}

#[test]
fn transition_pair_endpoints_and_no_transition() {
    let from = sized_box(Some(40), Some(20), None)
        .background(Color(200, 0, 0))
        .build();
    let to = sized_box(Some(40), Some(20), None)
        .background(Color(0, 0, 200))
        .build();
    assert!(frame_has_color(
        &transition_pair(
            SwitchTransition::Fade,
            AnimationSpec::default(),
            1.0,
            from.clone(),
            to.clone(),
        ),
        Color(0, 0, 200)
    ));
    assert!(frame_has_color(
        &transition_pair(
            SwitchTransition::Fade,
            AnimationSpec::default(),
            0.0,
            from.clone(),
            to.clone(),
        ),
        Color(200, 0, 0)
    ));
    // None: jump straight to the incoming view at any progress.
    assert!(frame_has_color(
        &transition_pair(
            SwitchTransition::None,
            AnimationSpec::default(),
            0.25,
            from,
            to,
        ),
        Color(0, 0, 200)
    ));
}

fn frame_has_color(view: &View, expected: Color) -> bool {
    let mut frame = Frame::new(120, 80, Color(0, 0, 0)).unwrap();
    frame.render(view).unwrap();
    frame.pixels().contains(&expected)
}

struct RetargetApp {
    alt: bool,
}

impl Application for RetargetApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        Column::new()
            .spacing(8)
            .child(
                AnimatedContainer::new(key("test-anim", "box"))
                    .spec(AnimationSpec::new(
                        Duration::from_millis(10_000),
                        Curve::Linear,
                    ))
                    .background(if self.alt {
                        Color(210, 110, 60)
                    } else {
                        Color(10, 20, 30)
                    })
                    .padding(20)
                    .rounded(4)
                    .child(Text::new("box").color(theme.colors.on_surface))
                    .build(ctx),
            )
            .child(Button::new("Toggle").id(ButtonId(10)))
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == ButtonId(10) {
            self.alt = !self.alt;
        }
    }
}

#[test]
fn retarget_continues_from_current_value_without_jump() {
    let mut runtime = Runtime::new(config(480, 640), RetargetApp { alt: false }).unwrap();
    let frame_colors = |runtime: &Runtime<RetargetApp>| runtime.frame().pixels().to_vec();
    assert!(
        frame_colors(&runtime).contains(&Color(10, 20, 30)),
        "starts at the first target"
    );

    click(&mut runtime, ButtonId(10)); // retarget toward B
    let base = Instant::now();
    runtime.tick(base + Duration::from_millis(5000)).unwrap();
    runtime.render().unwrap();
    let mid = Color(110, 65, 45);
    assert!(
        frame_colors(&runtime).contains(&mid),
        "halfway color at 50% of 10s linear"
    );

    click(&mut runtime, ButtonId(10)); // retarget back mid-flight
    runtime.render().unwrap();
    assert!(
        frame_colors(&runtime).contains(&mid),
        "no jump: still the interpolated value right after retarget"
    );
    assert!(
        !frame_colors(&runtime).contains(&Color(210, 110, 60)),
        "never snapped to the far target"
    );

    let base = Instant::now();
    runtime.tick(base + Duration::from_millis(12_000)).unwrap();
    runtime.render().unwrap();
    assert!(
        frame_colors(&runtime).contains(&Color(10, 20, 30)),
        "completes back at the first target"
    );
    assert_eq!(
        runtime.frame_wait(Instant::now()),
        None,
        "runtime rests after the last animation completes"
    );
}

struct IdentityApp {
    show: bool,
    captured: Arc<Mutex<Vec<AnimationController>>>,
}

impl Application for IdentityApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let controller = ctx.animation(
            &key("test-anim", "owned"),
            AnimationSpec::new(Duration::from_millis(1000), Curve::Linear),
        );
        self.captured.lock().unwrap().push(controller);
        let mut column = Column::new()
            .spacing(8)
            .child(Button::new("Toggle").id(ButtonId(10)));
        if self.show {
            column = column.child(
                AnimatedOpacity::new(key("test-anim", "box"))
                    .opacity(200)
                    .child(
                        Container::new()
                            .child(Text::new("box").color(theme.colors.on_surface))
                            .background(theme.colors.primary)
                            .padding(10)
                            .build(),
                    )
                    .build(ctx),
            );
        }
        column.build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == ButtonId(10) {
            self.show = !self.show;
        }
    }
}

#[test]
fn claimed_controller_identity_persists_and_releases_with_its_widget() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let mut runtime = Runtime::new(
        config(480, 640),
        IdentityApp {
            show: true,
            captured: captured.clone(),
        },
    )
    .unwrap();
    click(&mut runtime, ButtonId(10)); // hide
    click(&mut runtime, ButtonId(10)); // show again (rebuilds)

    let handles = captured.lock().unwrap().clone();
    assert!(
        handles.len() >= 3,
        "claimed on every build: {}",
        handles.len()
    );
    // Same inner: seeking the first handle moves the latest.
    handles[0].seek(0.42);
    assert_eq!(handles[handles.len() - 1].progress(), 0.42);

    // The animated box's controller lives under its derived key
    // while visible and is released once hidden.
    let box_anim_key = key("test-anim", "box:anim");
    assert!(
        runtime
            .widget_state::<AnimationController>(&box_anim_key)
            .is_some(),
        "visible box retains its controller"
    );
    click(&mut runtime, ButtonId(10)); // hide
    assert!(
        runtime
            .widget_state::<AnimationController>(&box_anim_key)
            .is_none(),
        "hidden box releases its controller"
    );
}

struct SchedulerApp {
    captured: Arc<Mutex<Option<AnimationController>>>,
}

impl Application for SchedulerApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let controller = ctx.animation(
            &key("test-anim", "sched"),
            AnimationSpec::new(Duration::from_millis(1000), Curve::Linear),
        );
        *self.captured.lock().unwrap() = Some(controller.clone());
        let width = controller
            .value(&Tween::new(0.0f32, 120.0))
            .round()
            .max(0.0) as usize;
        Column::new()
            .spacing(8)
            .child(sized_box(Some(width.max(1)), Some(20), None).background(theme.colors.primary))
            .child(Button::new("Play").id(ButtonId(10)))
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == ButtonId(10)
            && let Some(controller) = self.captured.lock().unwrap().as_ref()
        {
            controller.play();
        }
    }
}

#[test]
fn scheduler_requests_frames_only_while_animating_and_suspends_cleanly() {
    let captured = Arc::new(Mutex::new(None));
    let mut runtime = Runtime::new(
        config(480, 640),
        SchedulerApp {
            captured: captured.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        runtime.frame_wait(Instant::now()),
        None,
        "at rest before play"
    );

    click(&mut runtime, ButtonId(10));
    assert!(
        runtime.frame_wait(Instant::now()).is_some(),
        "playing animation requests frames"
    );

    let t0 = Instant::now();
    let outcome = runtime.tick(t0 + Duration::from_millis(400)).unwrap();
    assert!(outcome.needs_next_frame, "still playing at ~40%");
    let progress_mid = captured.lock().unwrap().as_ref().unwrap().progress();
    assert!(progress_mid > 0.3 && progress_mid < 0.6, "{progress_mid}");

    // Suspend: ticks render nothing and consume no animation time.
    runtime.pause().unwrap();
    let suspended_at = t0 + Duration::from_secs(30);
    let outcome = runtime.tick(suspended_at).unwrap();
    assert!(!outcome.rendered, "suspended tick renders nothing");
    runtime.resume().unwrap();

    // First tick after resume: the suspended gap must not jump.
    runtime
        .tick(suspended_at + Duration::from_millis(16))
        .unwrap();
    let progress_resumed = captured.lock().unwrap().as_ref().unwrap().progress();
    assert!(
        (progress_resumed - progress_mid).abs() < 0.05,
        "no jump across suspension ({progress_mid} -> {progress_resumed})"
    );

    let outcome = runtime
        .tick(suspended_at + Duration::from_millis(2000))
        .unwrap();
    assert!(!outcome.needs_next_frame, "finished");
    assert_eq!(
        runtime.frame_wait(Instant::now()),
        None,
        "back to rest after completion"
    );
}

struct OverlayAnimState {
    overlays: OverlayStack<String>,
    base_hits: Arc<AtomicUsize>,
}

impl OverlayAnimState {
    fn new(hits: Arc<AtomicUsize>) -> Self {
        Self {
            overlays: OverlayStack::new(),
            base_hits: hits,
        }
    }
}

struct OverlayAnimApp {
    base_hits: Arc<AtomicUsize>,
}

const OVERLAY_BARRIER: ButtonId = ButtonId(99);
const OVERLAY_SPEC_MS: u64 = 300;

impl Application for OverlayAnimApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        ctx.set_theme(theme.clone());
        let viewport = ctx.viewport();
        let state_key = key("test-anim", "overlay-demo");
        let overlay_key = key("test-anim", "overlay-anim");
        let spec = AnimationSpec::new(Duration::from_millis(OVERLAY_SPEC_MS), Curve::EaseOut);
        // Pre-claim the overlay controller (single known id) so
        // the state claim below can prune finished exits.
        let overlay_controller = ctx.animation(&overlay_key, spec);

        let snapshot: Vec<(OverlayId, bool)> = {
            let state = ctx.state::<OverlayAnimState>(&state_key, || {
                OverlayAnimState::new(self.base_hits.clone())
            });
            let closing_done = state
                .overlays
                .iter()
                .any(|entry| entry.closing && overlay_controller.is_completed());
            if closing_done {
                state
                    .overlays
                    .retain(|entry| !(entry.closing && overlay_controller.is_completed()));
            }
            state
                .overlays
                .iter()
                .map(|entry| (entry.id, entry.closing))
                .collect()
        };

        ctx.bind_button(
            ButtonId(10),
            state_key.clone(),
            |state: &mut OverlayAnimState| {
                state.base_hits.fetch_add(1, Ordering::SeqCst);
                true
            },
        );
        ctx.bind_button(
            ButtonId(11),
            state_key.clone(),
            |state: &mut OverlayAnimState| {
                state.overlays.push(OverlayEntry::new(
                    OverlayId(1),
                    OverlayKind::Dialog,
                    "dialog".to_string(),
                ));
                true
            },
        );
        ctx.bind_button(
            ButtonId(12),
            state_key.clone(),
            |state: &mut OverlayAnimState| match state.overlays.top() {
                Some(top) => state.overlays.begin_close(top.id),
                None => false,
            },
        );
        ctx.bind_button(
            OVERLAY_BARRIER,
            state_key.clone(),
            |state: &mut OverlayAnimState| match state.overlays.top() {
                Some(top) if !top.closing && top.dismiss_on_barrier => {
                    let id = top.id;
                    state.overlays.begin_close(id)
                }
                _ => false,
            },
        );

        let base = SizedBox::new()
            .size(
                viewport.available_width().max(1.0) as usize,
                viewport.visible_height().max(1.0) as usize,
            )
            .child(
                Column::new()
                    .spacing(8)
                    .child(Button::new("Base").id(ButtonId(10)))
                    .child(Button::new("Open").id(ButtonId(11))),
            )
            .build();

        let mut views = Vec::new();
        for (_id, closing) in snapshot {
            let content = Container::new()
                .child(
                    Column::new()
                        .spacing(8)
                        .padding(16)
                        .child(Text::new("Dialog").color(theme.colors.on_surface))
                        .child(Button::new("Close").id(ButtonId(12)))
                        .build(),
                )
                .background(theme.colors.elevated)
                .rounded(12)
                .padding(8)
                .build();
            views.push(
                OverlayView::new(OverlayKind::Dialog, content)
                    .animated(overlay_key.clone(), spec, SwitchTransition::Fade)
                    .closing(closing),
            );
        }
        overlay_host_animated(base, ctx, &viewport, views, OVERLAY_BARRIER)
    }
}

#[test]
fn closing_overlay_barrier_blocks_base_and_releases_after_exit() {
    let hits = Arc::new(AtomicUsize::new(0));
    let mut runtime = Runtime::new(
        config(480, 640),
        OverlayAnimApp {
            base_hits: hits.clone(),
        },
    )
    .unwrap();

    click(&mut runtime, ButtonId(11)); // open dialog
    assert!(
        !try_click(&mut runtime, ButtonId(10)),
        "modal barrier blocks the base while open"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    click(&mut runtime, ButtonId(12)); // begin exit animation
    assert!(
        !try_click(&mut runtime, ButtonId(10)),
        "during exit the barrier stays above panel and base"
    );
    assert!(
        !try_click(&mut runtime, ButtonId(12)),
        "the dying panel's own buttons are unreachable during exit"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // Let the exit finish; the next build prunes the entry.
    let base = Instant::now();
    runtime
        .tick(base + Duration::from_millis(OVERLAY_SPEC_MS * 4))
        .unwrap();
    runtime.render().unwrap();

    click(&mut runtime, ButtonId(10));
    assert_eq!(hits.load(Ordering::SeqCst), 1, "base reachable after exit");
    assert_eq!(
        runtime.frame_wait(Instant::now()),
        None,
        "runtime rests after the overlay exit completes"
    );
}

#[test]
fn gallery_animation_screen_animates_and_rests() {
    let config = config(640, 900);
    let mut runtime =
        Runtime::new(config, GalleryApp::with_screen(GalleryScreen::Animation)).unwrap();
    // Curves start playing on first build (play_if_new).
    assert!(
        runtime.frame_wait(Instant::now()).is_some(),
        "claimed curve controllers request frames"
    );
    let base = Instant::now();
    runtime.tick(base + Duration::from_millis(3000)).unwrap();
    runtime.render().unwrap();
    assert_eq!(
        runtime.frame_wait(Instant::now()),
        None,
        "all gallery animations complete and the runtime rests"
    );
    assert!(
        runtime
            .frame()
            .pixels()
            .iter()
            .any(|&pixel| pixel == MaterialTheme::light().colors.primary),
        "curve bars painted at full width"
    );
}

// --- Navigator switcher: interruption + resize (M08.1) --------------------

#[derive(Clone, Debug, PartialEq)]
enum SwitchScreen {
    Root,
    Detail,
    Settings,
}

struct SwitchState {
    nav: kairux::widgets::Navigator<SwitchScreen>,
}

struct SwitchApp;

const SWITCH_PUSH: ButtonId = ButtonId(10);
const SWITCH_PUSH2: ButtonId = ButtonId(11);

impl Application for SwitchApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        use kairux::widgets::Navigator;
        let key = WidgetKey::new("switch-test", "state");
        let current = {
            let state = ctx.state::<SwitchState>(&key, || SwitchState {
                nav: Navigator::new(SwitchScreen::Root),
            });
            state.nav.current().clone()
        };
        ctx.bind_button(SWITCH_PUSH, key.clone(), |s: &mut SwitchState| {
            s.nav.push(SwitchScreen::Detail);
            true
        });
        ctx.bind_button(SWITCH_PUSH2, key.clone(), |s: &mut SwitchState| {
            s.nav.push(SwitchScreen::Settings);
            true
        });
        let label = match current {
            SwitchScreen::Root => "RootScreen",
            SwitchScreen::Detail => "DetailScreen",
            SwitchScreen::Settings => "SettingsScreen",
        };
        let panel = Column::new()
            .spacing(4)
            .child(Text::new(label).color(theme.colors.on_surface))
            .build();
        let switcher = {
            let state = ctx
                .peek_state::<SwitchState>(&key)
                .expect("switch state claimed above");
            state.nav.switcher(
                WidgetKey::new("switch-test", "switcher"),
                AnimationSpec::new(Duration::from_millis(1000), Curve::Linear),
                panel,
            )
        }
        .build(ctx);
        Column::new()
            .spacing(8)
            .child(Button::new("Push detail").id(SWITCH_PUSH))
            .child(Button::new("Push settings").id(SWITCH_PUSH2))
            .child(switcher)
            .build()
    }
}

fn switch_has<A: Application>(runtime: &Runtime<A>, label: &str) -> bool {
    runtime
        .semantics_tree()
        .iter()
        .any(|node| node.label.as_deref() == Some(label))
}

#[test]
fn navigator_switcher_interruption_and_resize_settle() {
    use kairux::runtime::Event;

    let mut runtime = Runtime::new(config(480, 800), SwitchApp).unwrap();
    runtime.render().unwrap();
    assert!(switch_has(&runtime, "RootScreen"));

    click(&mut runtime, SWITCH_PUSH);
    // Mid-transition, then resize to a fractional-density
    // narrow viewport: the transition must survive it.
    runtime
        .tick(Instant::now() + Duration::from_millis(300))
        .unwrap();
    runtime
        .dispatch(Event::Resize {
            width: 393,
            height: 840,
            density: 2.75,
        })
        .unwrap();
    runtime.render().unwrap();

    // Interrupt: push again before settling. The outgoing
    // snapshot retargets to the newest screen only.
    click(&mut runtime, SWITCH_PUSH2);
    runtime
        .tick(Instant::now() + Duration::from_millis(2_000))
        .unwrap();
    runtime.render().unwrap();

    assert!(
        switch_has(&runtime, "SettingsScreen"),
        "newest screen settled"
    );
    assert!(
        !switch_has(&runtime, "DetailScreen"),
        "interrupted outgoing released"
    );
    assert!(
        !switch_has(&runtime, "RootScreen"),
        "original outgoing released"
    );
    assert!(
        runtime.frame_wait(Instant::now()).is_none(),
        "scheduling terminates when the transition completes"
    );
}

// --- Unified reduced motion (M08.2) ------------------------------------------

struct ReducedProbeApp;

impl Application for ReducedProbeApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let controller = ctx.animation(
            &WidgetKey::new("reduced", "probe"),
            AnimationSpec::medium(theme),
        );
        controller.play_if_new();
        let percent = (controller.progress() * 100.0).round() as u32;
        Text::new(format!("P{percent}"))
            .color(theme.colors.on_surface)
            .build()
    }
}

fn reduced_config(theme_reduced: bool) -> AppConfig {
    use kairux::material::MaterialTheme;
    let theme = MaterialTheme::light().derived(|t| {
        t.tokens.motion.reduced_motion = theme_reduced;
    });
    config(320, 200).with_theme(theme)
}

fn probe_percent(runtime: &Runtime<ReducedProbeApp>) -> u32 {
    runtime
        .semantics_tree()
        .iter()
        .find_map(|node| node.label.as_deref())
        .and_then(|label| label.strip_prefix('P'))
        .and_then(|digits| digits.parse().ok())
        .expect("progress label")
}

#[test]
fn reduced_motion_precedence_override_wins_both_ways() {
    // Theme token reduced, no override: lands immediately.
    let mut runtime = Runtime::new(reduced_config(true), ReducedProbeApp).unwrap();
    runtime.render().unwrap();
    runtime
        .tick(Instant::now() + Duration::from_millis(16))
        .unwrap();
    runtime.render().unwrap();
    assert_eq!(probe_percent(&runtime), 100, "theme token reduces");

    // Theme token reduced, explicit override OFF: plays.
    let mut runtime = Runtime::new(reduced_config(true), ReducedProbeApp).unwrap();
    runtime.set_reduced_motion(false);
    runtime.render().unwrap();
    runtime
        .tick(Instant::now() + Duration::from_millis(16))
        .unwrap();
    runtime.render().unwrap();
    assert!(
        probe_percent(&runtime) < 100,
        "explicit override wins over theme token"
    );

    // Theme token normal, override ON: lands immediately.
    let mut runtime = Runtime::new(reduced_config(false), ReducedProbeApp).unwrap();
    runtime.set_reduced_motion(true);
    runtime.render().unwrap();
    runtime
        .tick(Instant::now() + Duration::from_millis(16))
        .unwrap();
    runtime.render().unwrap();
    assert_eq!(probe_percent(&runtime), 100, "host override reduces");
}

struct ToastProbeApp;

impl Application for ToastProbeApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        use kairux::widgets::{Toast, overlay_host};
        let viewport = ctx.viewport();
        let base = Column::new().child(Text::new("Base")).build();
        let mut views = Vec::new();
        if let Some(view) = Toast::new("Heads up")
            .expires_after(
                WidgetKey::new("reduced", "toast"),
                Duration::from_millis(400),
            )
            .themed_with(theme)
            .overlay(ctx)
        {
            views.push(view);
        }
        overlay_host(base, &viewport, views, ButtonId(99))
    }
}

#[test]
fn functional_toast_timer_ignores_reduced_motion() {
    let mut runtime = Runtime::new(config(320, 200), ToastProbeApp).unwrap();
    runtime.set_reduced_motion(true);
    runtime.render().unwrap();
    let present = |rt: &Runtime<ToastProbeApp>| {
        rt.semantics_tree()
            .iter()
            .any(|node| node.label.as_deref() == Some("Heads up"))
    };
    assert!(present(&runtime), "toast shown initially");
    runtime
        .tick(Instant::now() + Duration::from_millis(100))
        .unwrap();
    runtime.render().unwrap();
    assert!(
        present(&runtime),
        "functional timer not collapsed by reduced motion"
    );
    runtime
        .tick(Instant::now() + Duration::from_millis(500))
        .unwrap();
    runtime.render().unwrap();
    assert!(
        !present(&runtime),
        "functional timer expires at its duration"
    );
}

// --- Selective animation invalidation (M08.2) --------------------------------

#[derive(Clone)]
struct CountSnap {
    root: u64,
    regional: u64,
}

struct RegionalAnimApp {
    retained: bool,
    snaps: std::sync::Arc<std::sync::Mutex<Vec<CountSnap>>>,
}

impl Application for RegionalAnimApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let boxes = |ctx: &mut BuildContext,
                     snaps: &std::sync::Arc<std::sync::Mutex<Vec<CountSnap>>>| {
            let d = ctx.diagnostics();
            snaps.lock().unwrap().push(CountSnap {
                root: d.root_build_executions,
                regional: d.regional_build_executions,
            });
            let controller = ctx.animation(
                &WidgetKey::new("regional-anim", "box"),
                AnimationSpec::new(Duration::from_millis(1000), Curve::Linear),
            );
            controller.play_if_new();
            let v = controller.value(&Tween::new(0.0f32, 1.0));
            SizedBox::new()
                .size(120, 16)
                .background(Color(220, 40, 40))
                .build()
                .opacity((v * 255.0).round() as u8)
        };
        if self.retained {
            let snaps = self.snaps.clone();
            ctx.retained("anim-workload", move |ctx| boxes(ctx, &snaps))
        } else {
            boxes(ctx, &self.snaps)
        }
    }
}

#[test]
fn retained_animation_ticks_rebuild_regionally_not_root() {
    for retained in [true, false] {
        let snaps = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut runtime = Runtime::new(
            config(320, 200),
            RegionalAnimApp {
                retained,
                snaps: snaps.clone(),
            },
        )
        .unwrap();
        runtime.render().unwrap();
        let start = snaps.lock().unwrap().len();
        let base = Instant::now();
        for i in 0..20 {
            runtime
                .tick(base + Duration::from_millis(33 * (i + 1)))
                .unwrap();
        }
        runtime.render().unwrap();
        let snaps = snaps.lock().unwrap();
        let first = &snaps[start];
        let last = snaps.last().expect("builds recorded");
        let root_delta = last.root - first.root;
        let regional_delta = last.regional - first.regional;
        if retained {
            assert!(
                regional_delta >= 15,
                "retained ticks rebuild regionally: {regional_delta}"
            );
            assert!(
                root_delta <= 1,
                "retained ticks skip root builds: {root_delta}"
            );
        } else {
            assert!(
                root_delta >= 15,
                "root-owned ticks keep the root path: {root_delta}"
            );
            assert_eq!(regional_delta, 0);
        }
        assert!(
            runtime.frame_wait(Instant::now()).is_some() || last.regional + last.root > 0,
            "sanity"
        );
    }
}

// --- Diagnostic precision (M09.1) --------------------------------------------

struct DiagCaptureApp {
    snaps: std::sync::Arc<std::sync::Mutex<Vec<kairux::widgets::DiagnosticsInfo>>>,
}

impl Application for DiagCaptureApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        self.snaps
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(ctx.diagnostics().clone());
        let controller = ctx.animation(
            &WidgetKey::new("diag", "probe"),
            AnimationSpec::new(Duration::from_millis(1000), Curve::Linear),
        );
        controller.play_if_new();
        Text::new(format!("P{}", (controller.progress() * 100.0) as u32))
            .color(theme.colors.on_surface)
            .build()
    }
}

#[test]
fn diagnostics_fields_propagate_and_gpu_metric_is_canonical() {
    let snaps = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut runtime = Runtime::new(
        config(320, 200),
        DiagCaptureApp {
            snaps: snaps.clone(),
        },
    )
    .unwrap();
    runtime.render().unwrap();
    runtime
        .tick(Instant::now() + Duration::from_millis(33))
        .unwrap();
    runtime.render().unwrap();
    let snaps = snaps.lock().unwrap();
    let diag = snaps.last().expect("diagnostics captured");
    assert!(
        diag.animation_registry_total >= 1,
        "claimed controller counted"
    );
    assert!(
        diag.animation_registry_active >= 1,
        "playing controller active"
    );
    assert_eq!(
        diag.gpu_time_ms,
        diag.gpu_execution_ms.unwrap_or(0.0),
        "gpu_time_ms is the canonical projection of gpu_execution_ms"
    );
    // CPU backend: durations are measured fields (zero here),
    // present and well-formed rather than missing.
    assert!(diag.gpu_prep_ms >= 0.0 && diag.gpu_record_ms >= 0.0);
    assert!(diag.gpu_fence_wait_ms >= 0.0 && diag.gpu_readback_ms >= 0.0);
    assert_eq!(diag.gpu_errors, 0, "no GPU errors on the CPU path");
}
