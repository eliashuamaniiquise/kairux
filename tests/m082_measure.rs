//! M08.2 measurement harness (ignored by default):
//! representative animation workloads through the real
//! Runtime, reporting root/regional build counts, layout
//! cache activity and frame times from diagnostics.
//! Run: cargo test --release --test m082_measure -- --ignored --nocapture

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::Runtime;
use kairux::widgets::{
    AnimationSpec, BuildContext, Button, Column, Curve, Navigator, OverlayKind, OverlayView,
    SizedBox, SwitchTransition, Text, Transform, Tween, Widget, WidgetKey, overlay_host_animated,
};
use kairux::{ButtonId, Color, View};

const RED: Color = Color(220, 40, 40);
const GREEN: Color = Color(40, 190, 60);

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Opacity,
    Color,
    Translation,
    Scale,
    Rotation,
    Size,
}

#[derive(Clone)]
struct DiagSnap {
    root: u64,
    regional: u64,
    layout_hits: u64,
    layout_misses: u64,
    layout_ms: f64,
    draw_commands: u64,
    glyph_misses: u64,
}

#[derive(Clone)]
struct WorkloadApp {
    mode: Mode,
    count: usize,
    retained: bool,
    snaps: Arc<Mutex<Vec<DiagSnap>>>,
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Opacity => "opacity",
        Mode::Color => "color",
        Mode::Translation => "translation",
        Mode::Scale => "scale",
        Mode::Rotation => "rotation",
        Mode::Size => "size",
    }
}

fn record_snap(ctx: &BuildContext, snaps: &Arc<Mutex<Vec<DiagSnap>>>) {
    let d = ctx.diagnostics();
    snaps.lock().unwrap().push(DiagSnap {
        root: d.root_build_executions,
        regional: d.regional_build_executions,
        layout_hits: d.layout_cache_hits,
        layout_misses: d.layout_cache_misses,
        layout_ms: d.layout_ms,
        draw_commands: d.draw_commands as u64,
        glyph_misses: d.glyph_misses,
    });
}

fn boxes(
    ctx: &mut BuildContext,
    mode: Mode,
    count: usize,
    snaps: &Arc<Mutex<Vec<DiagSnap>>>,
) -> View {
    record_snap(ctx, snaps);
    let spec = AnimationSpec::new(Duration::from_millis(1000), Curve::Linear);
    let mut column = Column::new().spacing(2);
    for i in 0..count {
        let controller = ctx.animation(
            &WidgetKey::new("m082", format!("box-{i}")),
            spec,
        );
        controller.play_if_new();
        let v = controller.value(&Tween::new(0.0f32, 1.0));
        let plain = SizedBox::new().size(120, 16).background(RED).build();
        let view = match mode {
            Mode::Opacity => plain.opacity((v.clamp(0.0, 1.0) * 255.0).round() as u8),
            Mode::Color => SizedBox::new()
                .size(120, 16)
                .background(controller.value(&Tween::new(RED, GREEN)))
                .build(),
            Mode::Translation => Transform::new()
                .translation(v * 100.0, 0.0)
                .child_view(plain)
                .build(),
            Mode::Scale => Transform::new()
                .scale(0.5 + 0.5 * v)
                .child_view(plain)
                .build(),
            Mode::Rotation => Transform::new()
                .rotation(v * 1.57)
                .child_view(plain)
                .build(),
            Mode::Size => SizedBox::new()
                .width((40.0 + 120.0 * v) as usize)
                .height(16)
                .background(RED)
                .build(),
        };
        column = column.child(view);
    }
    column.build()
}

impl Application for WorkloadApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        if self.retained {
            let mode = self.mode;
            let count = self.count;
            let snaps = self.snaps.clone();
            ctx.retained("workload", move |ctx| boxes(ctx, mode, count, &snaps))
        } else {
            boxes(ctx, self.mode, self.count, &self.snaps)
        }
    }
}

fn config() -> AppConfig {
    "width = 480\nheight = 800\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap()
}

fn measure<A: Application>(runtime: &mut Runtime<A>, snaps: &Arc<Mutex<Vec<DiagSnap>>>, label: &str) {
    runtime.render().unwrap();
    let start_len = snaps.lock().unwrap().len();
    // Drive frames only through tick() with a virtual
    // clock (hosts do the same): tick flushes due frames
    // internally, and render() would reset the scheduler
    // reference to wall time between virtual ticks.
    let base = Instant::now();
    let mut times = Vec::new();
    for i in 0..30 {
        let t = Instant::now();
        runtime.tick(base + Duration::from_millis(33 * (i + 1))).unwrap();
        times.push(t.elapsed());
    }
    runtime.render().unwrap();
    let snaps = snaps.lock().unwrap();
    let window = &snaps[start_len.min(snaps.len())..];
    let (first, last) = match (window.first(), snaps.last()) {
        (Some(f), Some(l)) => (f, l),
        _ => {
            eprintln!("MEASURE {label} no-snapshots");
            return;
        }
    };
    let mut sorted = times.clone();
    sorted.sort();
    let p50 = sorted[15];
    let p95 = sorted[28];
    eprintln!(
        "MEASURE {label} p50={p50:?} p95={p95:?} root_delta={} regional_delta={} layout_hits={} layout_misses={} layout_ms_last={:.3} draw_last={} glyph_misses_delta={}",
        last.root.saturating_sub(first.root),
        last.regional.saturating_sub(first.regional),
        window.iter().map(|s| s.layout_hits).sum::<u64>(),
        window.iter().map(|s| s.layout_misses).sum::<u64>(),
        last.layout_ms,
        last.draw_commands,
        last.glyph_misses.saturating_sub(first.glyph_misses),
    );
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_workloads() {
    let modes = [
        Mode::Opacity,
        Mode::Color,
        Mode::Translation,
        Mode::Scale,
        Mode::Rotation,
        Mode::Size,
    ];
    for mode in modes {
        for count in [1usize, 10, 100] {
            for retained in [false, true] {
                let snaps = Arc::new(Mutex::new(Vec::new()));
                let app = WorkloadApp {
                    mode,
                    count,
                    retained,
                    snaps: snaps.clone(),
                };
                let mut runtime = Runtime::new(config(), app).unwrap();
                measure(
                    &mut runtime,
                    &snaps,
                    &format!(
                        "mode={} count={} owner={}",
                        mode_name(mode),
                        count,
                        if retained { "retained" } else { "root" }
                    ),
                );
            }
        }
    }
}

// --- Navigation Slide + Overlay Scale workloads -----------------------------

struct NavSlideApp {
    snaps: Arc<Mutex<Vec<DiagSnap>>>,
}

#[derive(Clone, Copy, PartialEq)]
enum NavScreen {
    Root,
    Detail,
}

struct NavSlideState {
    nav: Navigator<NavScreen>,
}

impl Application for NavSlideApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let key = WidgetKey::new("m082-nav", "state");
        let current = {
            let state = ctx.state::<NavSlideState>(&key, || NavSlideState {
                nav: Navigator::new(NavScreen::Root),
            });
            *state.nav.current()
        };
        ctx.bind_button(ButtonId(10), key.clone(), |s: &mut NavSlideState| {
            s.nav.push(NavScreen::Detail);
            true
        });
        let label = match current {
            NavScreen::Root => "Root",
            NavScreen::Detail => "Detail",
        };
        let snaps = self.snaps.clone();
        let retained = ctx.retained("nav-region", move |ctx| {
            record_snap(ctx, &snaps);
            let key2 = WidgetKey::new("m082-nav", "state");
            let panel = Text::new(label).color(Color(20, 20, 20)).build();
            let state = ctx
                .peek_state::<NavSlideState>(&key2)
                .expect("state claimed by the outer build");
            state
                .nav
                .switcher(
                    WidgetKey::new("m082-nav", "switcher"),
                    AnimationSpec::new(Duration::from_millis(1000), Curve::Linear),
                    panel,
                )
                .build(ctx)
        });
        let _ = current;
        Column::new()
            .spacing(8)
            .child(Button::new("Push").id(ButtonId(10)))
            .child(retained)
            .build()
    }
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_nav_and_overlay() {
    // Navigation Slide inside a retained boundary.
    let snaps = Arc::new(Mutex::new(Vec::new()));
    let mut runtime = Runtime::new(
        config(),
        NavSlideApp {
            snaps: snaps.clone(),
        },
    )
    .unwrap();
    runtime.render().unwrap();
    // Click Push via semantics.
    let node = runtime
        .semantics_tree()
        .iter()
        .find(|n| n.label.as_deref() == Some("Push"))
        .expect("push button")
        .clone();
    let (x, y, w, h) = node.bounds;
    assert!(runtime.pointer_down((x + w / 2.0) as usize, (y + h / 2.0) as usize));
    runtime.pointer_up((x + w / 2.0) as usize, (y + h / 2.0) as usize);
    measure(&mut runtime, &snaps, "nav-slide owner=retained");
}

// --- Overlay Scale workload --------------------------------------------------

#[derive(Default)]
struct OverlayScaleState {
    open: bool,
}

struct OverlayScaleApp {
    snaps: Arc<Mutex<Vec<DiagSnap>>>,
}

impl Application for OverlayScaleApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        record_snap(ctx, &self.snaps);
        let viewport = ctx.viewport();
        let key = WidgetKey::new("m082-overlay", "state");
        let open = ctx.state::<OverlayScaleState>(&key, OverlayScaleState::default).open;
        ctx.bind_button(ButtonId(20), key.clone(), |s: &mut OverlayScaleState| {
            s.open = true;
            true
        });
        let base = Column::new()
            .spacing(8)
            .child(Button::new("Open").id(ButtonId(20)))
            .build();
        let views = if open {
            vec![OverlayView::new(
                OverlayKind::Dialog,
                SizedBox::new().size(200, 100).background(RED).build(),
            )
            .animated(
                WidgetKey::new("m082-overlay", "anim"),
                AnimationSpec::new(Duration::from_millis(1000), Curve::Linear),
                SwitchTransition::Scale,
            )]
        } else {
            Vec::new()
        };
        overlay_host_animated(base, ctx, &viewport, views, ButtonId(21))
    }
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_overlay_scale() {
    let snaps = Arc::new(Mutex::new(Vec::new()));
    let mut runtime = Runtime::new(
        config(),
        OverlayScaleApp {
            snaps: snaps.clone(),
        },
    )
    .unwrap();
    runtime.render().unwrap();
    let node = runtime
        .semantics_tree()
        .iter()
        .find(|n| n.label.as_deref() == Some("Open"))
        .expect("open button")
        .clone();
    let (x, y, w, h) = node.bounds;
    assert!(runtime.pointer_down((x + w / 2.0) as usize, (y + h / 2.0) as usize));
    runtime.pointer_up((x + w / 2.0) as usize, (y + h / 2.0) as usize);
    measure(&mut runtime, &snaps, "overlay-scale owner=root");
}

// --- Swipe scrub workload (M08.4) ---------------------------------------------

struct SwipeMeasureApp {
    retained: bool,
    handle: kairux::widgets::SwipeBackHandle,
    snaps: Arc<Mutex<Vec<DiagSnap>>>,
}

fn swipe_measure_panel(
    ctx: &mut BuildContext,
    controller: &kairux::widgets::AnimationController,
    handle: &kairux::widgets::SwipeBackHandle,
    snaps: &Arc<Mutex<Vec<DiagSnap>>>,
    width: f32,
) -> View {
    record_snap(ctx, snaps);
    let _observed = ctx.observe(handle.progress_signal());
    kairux::widgets::swipe_back_detector(
        WidgetKey::new("m082-swipe", "det"),
        controller.clone(),
        width,
        handle.clone(),
        SizedBox::new().size(480, 200).background(RED).build(),
    )
    .build(ctx)
}

impl Application for SwipeMeasureApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let spec = AnimationSpec::new(Duration::from_millis(1000), Curve::Linear);
        let controller = ctx.animation(&WidgetKey::new("m082-swipe", "ctl"), spec);
        let width = ctx.viewport().available_width();
        if self.retained {
            let controller = controller.clone();
            let handle = self.handle.clone();
            let snaps = self.snaps.clone();
            ctx.retained("swipe-region", move |ctx| {
                swipe_measure_panel(ctx, &controller, &handle, &snaps, width)
            })
        } else {
            swipe_measure_panel(ctx, &controller, &self.handle, &self.snaps, width)
        }
    }
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_swipe_scrub() {
    use kairux::runtime::{Event, PointerButton, PointerDevice, PointerId};

    for retained in [false, true] {
        let snaps = Arc::new(Mutex::new(Vec::new()));
        let mut runtime = Runtime::new(
            config(),
            SwipeMeasureApp {
                retained,
                handle: kairux::widgets::SwipeBackHandle::new(),
                snaps: snaps.clone(),
            },
        )
        .unwrap();
        runtime.render().unwrap();
        let start_len = snaps.lock().unwrap().len();
        let mut update_times = Vec::new();
        let mut t = 1_000_000u64;
        let send = |runtime: &mut Runtime<SwipeMeasureApp>, x: usize, y: usize, up: bool, t: u64| {
            let event = if up {
                Event::PointerUp {
                    button: PointerButton::Primary,
                    x,
                    y,
                    pointer: PointerId::PRIMARY,
                    device: PointerDevice::Mouse,
                    time_us: t,
                    modifiers: Default::default(),
                }
            } else {
                Event::PointerDown {
                    button: PointerButton::Primary,
                    x,
                    y,
                    pointer: PointerId::PRIMARY,
                    device: PointerDevice::Mouse,
                    time_us: t,
                    modifiers: Default::default(),
                }
            };
            runtime.dispatch(event).unwrap();
        };
        send(&mut runtime, 20, 30, false, t);
        for i in 1..=30usize {
            t += 33_000;
            let started = Instant::now();
            runtime
                .dispatch(Event::PointerMove {
                    button: PointerButton::Primary,
                    x: 20 + i * 12,
                    y: 30,
                    pointer: PointerId::PRIMARY,
                    device: PointerDevice::Mouse,
                    time_us: t,
                    modifiers: Default::default(),
                })
                .unwrap();
            runtime.render().unwrap();
            update_times.push(started.elapsed());
        }
        send(&mut runtime, 380, 30, true, t);
        let mut settle_times = Vec::new();
        let base = Instant::now();
        for i in 0..30 {
            let started = Instant::now();
            runtime.tick(base + Duration::from_millis(33 * (i + 1))).unwrap();
            settle_times.push(started.elapsed());
        }
        runtime.render().unwrap();
        let snaps = snaps.lock().unwrap();
        let window = &snaps[start_len.min(snaps.len())..];
        let (first, last) = (window.first(), snaps.last());
        let pct = |times: &[Duration], at: usize| -> Duration {
            let mut sorted = times.to_vec();
            sorted.sort();
            sorted[at.min(sorted.len() - 1)]
        };
        if let (Some(first), Some(last)) = (first, last) {
            eprintln!(
                "MEASURE swipe owner={} update_p50={:?} update_p95={:?} settle_p50={:?} settle_p95={:?} root_delta={} regional_delta={} layout_misses={} draw_last={}",
                if retained { "retained" } else { "root" },
                pct(&update_times, 15),
                pct(&update_times, 28),
                pct(&settle_times, 15),
                pct(&settle_times, 28),
                last.root - first.root,
                last.regional - first.regional,
                window.iter().map(|s| s.layout_misses).sum::<u64>(),
                last.draw_commands,
            );
        }
    }
}
