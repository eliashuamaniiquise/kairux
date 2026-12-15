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
    AnimationSpec, BuildContext, Button, Card, Column, Curve, Custom, Expanded,
    LinearProgressIndicator, Navigator, OverlayKind, OverlayView, Row, SizedBox, SwitchTransition,
    Text, Transform, Tween, Widget, WidgetKey, overlay_host_animated,
};
use kairux::{ButtonId, Color, CustomPaint, Frame, Paint, PaintSink, Point, Rect, View};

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
    retained_states: u64,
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
        retained_states: d.retained_states as u64,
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
        let controller = ctx.animation(&WidgetKey::new("m082", format!("box-{i}")), spec);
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

fn measure<A: Application>(
    runtime: &mut Runtime<A>,
    snaps: &Arc<Mutex<Vec<DiagSnap>>>,
    label: &str,
) {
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
        runtime
            .tick(base + Duration::from_millis(33 * (i + 1)))
            .unwrap();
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
        let open = ctx
            .state::<OverlayScaleState>(&key, OverlayScaleState::default)
            .open;
        ctx.bind_button(ButtonId(20), key.clone(), |s: &mut OverlayScaleState| {
            s.open = true;
            true
        });
        let base = Column::new()
            .spacing(8)
            .child(Button::new("Open").id(ButtonId(20)))
            .build();
        let views = if open {
            vec![
                OverlayView::new(
                    OverlayKind::Dialog,
                    SizedBox::new().size(200, 100).background(RED).build(),
                )
                .animated(
                    WidgetKey::new("m082-overlay", "anim"),
                    AnimationSpec::new(Duration::from_millis(1000), Curve::Linear),
                    SwitchTransition::Scale,
                ),
            ]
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
        let send =
            |runtime: &mut Runtime<SwipeMeasureApp>, x: usize, y: usize, up: bool, t: u64| {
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
            runtime
                .tick(base + Duration::from_millis(33 * (i + 1)))
                .unwrap();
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

// --- Route preservation workload (M08.5) --------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum PreserveScreen {
    Root,
    Detail,
}

struct PreserveMeasureState {
    nav: kairux::widgets::Navigator<PreserveScreen>,
}

struct PreserveMeasureApp {
    preservation: kairux::widgets::RoutePreservation,
    snaps: Arc<Mutex<Vec<DiagSnap>>>,
}

impl Application for PreserveMeasureApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        use kairux::widgets::{Checkbox, route_key};
        record_snap(ctx, &self.snaps);
        let skey = WidgetKey::new("m082-preserve", "state");
        let (entry, ids) = {
            let state = ctx.state::<PreserveMeasureState>(&skey, || PreserveMeasureState {
                nav: kairux::widgets::Navigator::new(PreserveScreen::Root),
            });
            (state.nav.current_entry_id(), state.nav.entry_ids().to_vec())
        };
        self.preservation.prepare(ctx, entry, &ids);
        ctx.bind_button(
            ButtonId(10),
            skey.clone(),
            |s: &mut PreserveMeasureState| {
                s.nav.push(PreserveScreen::Detail);
                true
            },
        );
        ctx.bind_button(
            ButtonId(13),
            skey.clone(),
            |s: &mut PreserveMeasureState| {
                s.nav.pop_to_root();
                true
            },
        );
        Column::new()
            .spacing(8)
            .child(Button::new("Push").id(ButtonId(10)))
            .child(Button::new("To root").id(ButtonId(13)))
            .child(
                Checkbox::new(
                    route_key(entry, &WidgetKey::new("m082-preserve", "check")),
                    ButtonId(14),
                )
                .label("Entry check")
                .build(ctx),
            )
            .child(Text::new("Root").color(theme.colors.on_surface))
            .build()
    }
}

fn rss_kb_measure() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmRSS:")
            .and_then(|rest| rest.trim().trim_end_matches(" kB").parse().ok())
    })
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_preservation_depths() {
    for depth in [1usize, 10, 50] {
        let snaps = Arc::new(Mutex::new(Vec::new()));
        let mut runtime = Runtime::new(
            config(),
            PreserveMeasureApp {
                preservation: kairux::widgets::RoutePreservation::new(64, Vec::new()),
                snaps: snaps.clone(),
            },
        )
        .unwrap();
        runtime.render().unwrap();
        let activate = |runtime: &mut Runtime<PreserveMeasureApp>, label: &str| {
            let node = runtime
                .semantics_tree()
                .iter()
                .find(|n| n.label.as_deref() == Some(label) && n.button_id.is_some())
                .unwrap_or_else(|| panic!("missing {label}"))
                .clone();
            let (x, y, w, h) = node.bounds;
            assert!(runtime.pointer_down((x + w / 2.0) as usize, (y + h / 2.0) as usize));
            runtime.pointer_up((x + w / 2.0) as usize, (y + h / 2.0) as usize);
        };
        // Toggle the root entry's checkbox, then deepen.
        activate(&mut runtime, "Entry check");
        for _ in 0..depth {
            activate(&mut runtime, "Push");
            runtime.render().unwrap();
        }
        let nodes_deep = runtime.semantics_tree().len();
        let started = Instant::now();
        activate(&mut runtime, "To root");
        runtime.render().unwrap();
        let restore = started.elapsed();
        let nodes_back = runtime.semantics_tree().len();
        let last = snaps.lock().unwrap().last().cloned();
        let root_delta_note = last.as_ref().map_or(0, |s| s.retained_states);
        eprintln!(
            "MEASURE preserve depth={depth} restore={restore:?} semantics_deep={nodes_deep} semantics_back={nodes_back} rss_kb={:?} retained_states_at_back={root_delta_note}",
            rss_kb_measure()
        );
        let after = Instant::now() + Duration::from_millis(33);
        runtime.tick(after).unwrap();
        assert!(
            runtime.frame_wait(after).is_none(),
            "idle scheduling after restore"
        );
    }
}

// --- Inspector cost workload (M09.2) ------------------------------------------

struct InspectorMeasureApp {
    count: usize,
    flip: Arc<std::sync::atomic::AtomicBool>,
}

impl Application for InspectorMeasureApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let alt = self.flip.load(std::sync::atomic::Ordering::SeqCst);
        let bg = if alt {
            Color(30, 80, 200)
        } else {
            Color(200, 30, 30)
        };
        let mut column = Column::new().spacing(0);
        for _ in 0..self.count {
            column = column.child(SizedBox::new().size(100, 10).background(bg).build());
        }
        let _ = theme;
        column.build()
    }
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_inspector_cost() {
    use kairux::LayoutDebugConfig;

    for count in [100usize, 1_000, 5_000] {
        for state in ["disabled", "enabled", "overlays"] {
            if state == "overlays" && !cfg!(debug_assertions) {
                eprintln!("MEASURE inspector count={count} state=overlays compiled-out-release");
                continue;
            }
            let flip = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let mut runtime = Runtime::new(
                config(),
                InspectorMeasureApp {
                    count,
                    flip: flip.clone(),
                },
            )
            .unwrap();
            match state {
                "enabled" => runtime.set_inspector_enabled(true),
                "overlays" => {
                    runtime.set_inspector_enabled(true);
                    runtime.set_layout_debug_config(LayoutDebugConfig::full());
                }
                _ => {}
            }
            runtime.render().unwrap();
            let mut times = Vec::new();
            let mut convert = Duration::ZERO;
            for _ in 0..20 {
                flip.store(
                    !flip.load(std::sync::atomic::Ordering::SeqCst),
                    std::sync::atomic::Ordering::SeqCst,
                );
                let started = Instant::now();
                runtime.render().unwrap();
                times.push(started.elapsed());
                if state != "disabled" {
                    let t = Instant::now();
                    let _ = runtime.inspector_snapshot();
                    convert += t.elapsed();
                }
            }
            times.sort();
            let nodes = runtime
                .inspector_snapshot()
                .map(|s| s.nodes.len())
                .unwrap_or(0);
            let est_bytes = runtime.inspector_snapshot().map_or(0, |s| {
                s.nodes
                    .iter()
                    .map(|n| 200 + n.path.len() * 8)
                    .sum::<usize>()
            });
            eprintln!(
                "MEASURE inspector count={count} state={state} p50={:?} p95={:?} convert_total={convert:?} nodes={nodes} truncated={} limit={} est_bytes~{est_bytes}",
                times[10],
                times[18],
                runtime
                    .inspector_snapshot()
                    .map(|s| s.truncated)
                    .unwrap_or(false),
                runtime
                    .inspector_snapshot()
                    .map(|s| s.node_limit)
                    .unwrap_or(0),
            );
        }
    }
}

// --- History summary cost (M09.3) ----------------------------------------------

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_history_summary() {
    let snaps: Arc<Mutex<Vec<DiagSnap>>> = Arc::new(Mutex::new(Vec::new()));
    let flip = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut runtime = Runtime::new(
        config(),
        InspectorMeasureApp {
            count: 10,
            flip: flip.clone(),
        },
    )
    .unwrap();
    runtime.render().unwrap();
    // Fill the 240-sample ring with alternating frames.
    let base = Instant::now();
    for i in 0..240 {
        flip.store(i % 2 == 0, std::sync::atomic::Ordering::SeqCst);
        runtime
            .tick(base + Duration::from_millis(33 * (i as u64 + 1)))
            .unwrap();
    }
    runtime.render().unwrap();
    let _ = &snaps;

    // Cached path: repeated exports reuse the generation cache.
    let started = Instant::now();
    for _ in 0..200 {
        let _ = runtime.export_profile_json("bench");
    }
    let cached_export = started.elapsed();

    // SIMULATED pre-cache cost: sorting 240 totals + percentiles
    // per call, replicated locally (the old summarize did this
    // on every snapshot).
    let totals: Vec<u64> = (0..240u64).map(|i| 1_000_000 + i * 137_000).collect();
    let started = Instant::now();
    for _ in 0..200 {
        let mut sorted = totals.clone();
        sorted.sort_unstable();
        let _ = (
            sorted[119],
            sorted[(95 * sorted.len()).div_ceil(100).max(1).min(sorted.len()) - 1],
            sorted[sorted.len() - 1],
        );
    }
    let simulated_recompute = started.elapsed();
    eprintln!(
        "MEASURE history-summary cached_export_200={cached_export:?} simulated_recompute_200={simulated_recompute:?}"
    );
}

// --- Runtime snapshot cost (M09.4) ---------------------------------------------

struct CountMeasureApp {
    count: usize,
    drop_half: Arc<std::sync::atomic::AtomicBool>,
}

impl Application for CountMeasureApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let limit = if self.drop_half.load(std::sync::atomic::Ordering::SeqCst) {
            self.count / 2
        } else {
            self.count
        };
        for i in 0..limit {
            let key = WidgetKey::new("bench", format!("k{i}"));
            let _ = ctx.state::<u32>(&key, || 0);
        }
        Text::new("Counts").color(theme.colors.on_surface).build()
    }
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_runtime_snapshot() {
    for count in [100usize, 1_000, 10_000] {
        let drop_half = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut runtime = Runtime::new(
            config(),
            CountMeasureApp {
                count,
                drop_half: drop_half.clone(),
            },
        )
        .unwrap();
        runtime.render().unwrap();
        let snap = runtime.runtime_snapshot();
        // Conversion cost: 50 on-demand snapshots averaged.
        let started = Instant::now();
        for _ in 0..50 {
            let _ = runtime.runtime_snapshot();
        }
        let convert_avg = started.elapsed() / 50;
        let rss_before = rss_kb_measure();
        drop_half.store(true, std::sync::atomic::Ordering::SeqCst);
        runtime.invalidate();
        runtime.flush().unwrap();
        runtime.render().unwrap();
        let after = runtime.runtime_snapshot();
        eprintln!(
            "MEASURE runtime-snapshot entries={count} convert_avg={convert_avg:?} entries_before={} entries_after_drop={} reclaimed={} rss_before={:?} rss_after={:?}",
            snap.state_entries,
            after.state_entries,
            after.gc_reclaimed_total,
            rss_before,
            rss_kb_measure(),
        );
    }
}

// --- Integer-translation fast path (R06.2) -----------------------------------

struct TranslationScene {
    offset: f32,
    bake: bool,
}

impl CustomPaint for TranslationScene {
    fn measure(&self) -> (usize, usize) {
        (480, 800)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        if !self.bake {
            canvas.translate(kairux::Vector::new(0.0, -self.offset));
        }
        for i in 0..12 {
            let y = 16.0 + i as f32 * 104.0 - if self.bake { self.offset } else { 0.0 };
            canvas.draw_rounded_rect(
                Rect::new(16.0, y, 448.0, 92.0),
                16.0,
                &Paint::solid(Color(252, 252, 252)),
            );
            canvas.draw_rounded_rect(
                Rect::new(32.0, y + 64.0, 380.0, 8.0),
                4.0,
                &Paint::solid(Color(210, 220, 240)),
            );
            canvas.draw_rounded_rect(
                Rect::new(32.0, y + 64.0, 160.0, 8.0),
                4.0,
                &Paint::solid(Color(30, 100, 220)),
            );
        }
    }
}

fn median_p95(mut samples: Vec<Duration>) -> (Duration, Duration) {
    samples.sort();
    let n = samples.len();
    (samples[n / 2], samples[(n * 95 / 100).min(n - 1)])
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_translation_fastpath() {
    let offsets: Vec<f32> = (0..30).map(|i| i as f32 * 37.0).collect();
    for (name, bake) in [("translated-canvas", false), ("baked-identity", true)] {
        let views: Vec<View> = offsets
            .iter()
            .map(|&o| Custom::from_paint(TranslationScene { offset: o, bake }).build())
            .collect();
        let mut frame = Frame::new(480, 800, Color(244, 244, 248)).unwrap();
        for v in &views[..5] {
            frame.render(v).unwrap();
        }
        let (mut walls, mut rasters) = (Vec::new(), Vec::new());
        for v in &views {
            let started = Instant::now();
            frame.render(v).unwrap();
            walls.push(started.elapsed());
            rasters.push(frame.frame_stats().raster_duration);
        }
        let (w_med, w_p95) = median_p95(walls);
        let (r_med, r_p95) = median_p95(rasters);
        eprintln!(
            "MEASURE translation-fastpath {name}: wall_med={w_med:?} wall_p95={w_p95:?} raster_med={r_med:?} raster_p95={r_p95:?} commands={} reused={}",
            frame.frame_stats().draw_commands,
            frame.frame_stats().commands_reused,
        );
    }
}

// --- Unified fingerprint cost (KPA-II.1) -------------------------------------
// `fingerprints()` is crate-private; measure it through the
// public Frame reuse path instead: identical re-renders report
// total_duration in FrameStats, dominated by fingerprinting,
// damage and layout hashing on unchanged trees.

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_fingerprint_trees() {
    fn wide(n: usize) -> View {
        let mut col = Column::new();
        for i in 0..n {
            col = col.child(Text::new(format!("node {i}")).build());
        }
        col.build()
    }
    fn deep(depth: usize) -> View {
        let mut view = Text::new("leaf").build();
        for _ in 0..depth {
            view = Column::new().child(view).build();
        }
        view
    }
    for (name, view) in [
        ("wide-100", wide(100)),
        ("wide-1000", wide(1000)),
        ("wide-10000", wide(10000)),
        ("deep-1000", deep(1000)),
    ] {
        let mut frame = Frame::new(480, 800, Color(244, 244, 248)).unwrap();
        frame.render(&view).unwrap();
        let mut totals = Vec::new();
        let mut layouts = Vec::new();
        for _ in 0..20 {
            frame.render(&view).unwrap();
            let stats = frame.frame_stats();
            debug_assert!(stats.reused_frame);
            totals.push(stats.total_duration);
            layouts.push(stats.layout_duration);
        }
        let (t_med, _) = median_p95(totals);
        let (l_med, _) = median_p95(layouts);
        eprintln!(
            "MEASURE fingerprint-frame {name}: reuse_total_med={t_med:?} layout_med={l_med:?}"
        );
    }
}

// --- Layout-cache restoration (KPA-II.2) -------------------------------------
// Phase costs come from FrameStats (layout_duration is the
// aggregated measure/restore/arrange phase; hits/misses are
// per-render deltas). No per-node timers.

fn layout_tree_wide(n: usize, leaf: &str) -> View {
    let mut col = Column::new();
    for i in 0..n {
        let text = if i == n / 2 {
            leaf.to_string()
        } else {
            format!("node {i}")
        };
        col = col.child(Text::new(text).build());
    }
    col.build()
}

fn measure_layout_case(name: &str, frames: &mut [Frame], views: &[View], warmup: usize) {
    let frame = &mut frames[0];
    for i in 0..warmup {
        frame.render(&views[i % views.len()]).unwrap();
    }
    let (mut totals, mut layouts, mut hits, mut misses) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (i, view) in views.iter().enumerate() {
        let _ = i;
        frame.render(view).unwrap();
        let stats = frame.frame_stats();
        totals.push(stats.total_duration);
        layouts.push(stats.layout_duration);
        hits.push(stats.layout_cache_hits);
        misses.push(stats.layout_cache_misses);
    }
    let (t_med, t_p95) = median_p95(totals);
    let (l_med, l_p95) = median_p95(layouts);
    let hits_med = {
        let mut h = hits.clone();
        h.sort();
        h[h.len() / 2]
    };
    let misses_med = {
        let mut m = misses.clone();
        m.sort();
        m[m.len() / 2]
    };
    eprintln!(
        "MEASURE layout {name}: total_med={t_med:?} total_p95={t_p95:?} layout_med={l_med:?} layout_p95={l_p95:?} hits_med={hits_med} misses_med={misses_med}"
    );
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_layout_cache() {
    let bg = Color(244, 244, 248);
    for n in [100usize, 1000, 10000] {
        // Cold (fresh frames): first-render miss path.
        let view = layout_tree_wide(n, "leaf");
        let mut colds = Vec::new();
        let mut cold_layouts = Vec::new();
        let mut cold_misses = Vec::new();
        for _ in 0..10 {
            let mut frame = Frame::new(480, 800, bg).unwrap();
            frame.render(&view).unwrap();
            let stats = frame.frame_stats();
            colds.push(stats.total_duration);
            cold_layouts.push(stats.layout_duration);
            cold_misses.push(stats.layout_cache_misses);
        }
        let (c_med, _) = median_p95(colds.clone());
        let (cl_med, _) = median_p95(cold_layouts);
        let mut cm = cold_misses.clone();
        cm.sort();
        eprintln!(
            "MEASURE layout cold-wide-{n}: total_med={c_med:?} layout_med={cl_med:?} misses_med={}",
            cm[cm.len() / 2]
        );

        // Unchanged frame (root hit + reuse).
        let mut frames = [Frame::new(480, 800, bg).unwrap()];
        let same: Vec<View> = (0..30).map(|_| layout_tree_wide(n, "leaf")).collect();
        measure_layout_case(&format!("hit-wide-{n}"), &mut frames, &same, 5);

        // Localized layout change (middle leaf text alternates).
        let mut frames = [Frame::new(480, 800, bg).unwrap()];
        let changed: Vec<View> = (0..30)
            .map(|i| layout_tree_wide(n, if i % 2 == 0 { "leaf-a" } else { "leaf-b" }))
            .collect();
        measure_layout_case(&format!("layout-change-wide-{n}"), &mut frames, &changed, 5);

        // Localized paint change (background on root via wrapper).
        let mut frames = [Frame::new(480, 800, bg).unwrap()];
        let painted: Vec<View> = (0..30)
            .map(|i| {
                let inner = layout_tree_wide(n, "leaf");
                if i % 2 == 0 {
                    inner.background(Color(240, 240, 248))
                } else {
                    inner.background(Color(236, 236, 244))
                }
            })
            .collect();
        measure_layout_case(&format!("paint-change-wide-{n}"), &mut frames, &painted, 5);
    }

    // Deep tree unchanged + localized change at the leaf.
    fn deep_tree(depth: usize, leaf: &str) -> View {
        let mut view = Text::new(leaf.to_string()).build();
        for _ in 0..depth {
            view = Column::new().child(view).build();
        }
        view
    }
    let mut frames = [Frame::new(480, 800, bg).unwrap()];
    let same_deep: Vec<View> = (0..30).map(|_| deep_tree(1000, "leaf")).collect();
    measure_layout_case("hit-deep-1000", &mut frames, &same_deep, 5);
    let mut frames = [Frame::new(480, 800, bg).unwrap()];
    let changed_deep: Vec<View> = (0..30)
        .map(|i| deep_tree(1000, if i % 2 == 0 { "leaf-a" } else { "leaf-b" }))
        .collect();
    measure_layout_case("layout-change-deep-1000", &mut frames, &changed_deep, 5);

    // Scroll-equivalent shift (transform moves, layout identical).
    let mut frames = [Frame::new(480, 800, bg).unwrap()];
    let shifted: Vec<View> = (0..30)
        .map(|i| {
            Transform::new()
                .translation(0.0, -(i as f32) * 37.0)
                .child(layout_tree_wide(1000, "leaf"))
                .build()
        })
        .collect();
    measure_layout_case("scroll-shift-wide-1000", &mut frames, &shifted, 5);

    // Insertion/removal and reorder alternation.
    fn wide_variant(n: usize, insert: bool, reorder: bool) -> View {
        let mut col = Column::new();
        let mut labels: Vec<String> = (0..n).map(|i| format!("node {i}")).collect();
        if insert {
            labels.insert(n / 2, "inserted".to_string());
        }
        if reorder {
            let last = labels.len() - 1;
            labels.swap(0, last);
        }
        for label in labels {
            col = col.child(Text::new(label).build());
        }
        col.build()
    }
    let mut frames = [Frame::new(480, 800, bg).unwrap()];
    let inserted: Vec<View> = (0..30)
        .map(|i| wide_variant(1000, i % 2 == 1, false))
        .collect();
    measure_layout_case("insert-remove-wide-1000", &mut frames, &inserted, 5);
    let mut frames = [Frame::new(480, 800, bg).unwrap()];
    let reordered: Vec<View> = (0..30)
        .map(|i| wide_variant(1000, false, i % 2 == 1))
        .collect();
    measure_layout_case("reorder-wide-1000", &mut frames, &reordered, 5);

    // Viewport resize and density alternation (layout key changes).
    for (name, second) in [
        ("resize-wide-1000", (481usize, 1.0f32)),
        ("density-wide-1000", (480usize, 1.25f32)),
    ] {
        let mut frame = Frame::new(480, 800, bg).unwrap();
        let view = layout_tree_wide(1000, "leaf");
        for _ in 0..5 {
            frame.render(&view).unwrap();
        }
        let (mut totals, mut layouts) = (Vec::new(), Vec::new());
        for i in 0..30 {
            if i % 2 == 0 {
                frame.resize_with_density_f32(480, 800, 1.0).unwrap();
            } else {
                frame
                    .resize_with_density_f32(second.0, 800, second.1)
                    .unwrap();
            }
            let started = Instant::now();
            frame.render(&view).unwrap();
            totals.push(started.elapsed());
            layouts.push(frame.frame_stats().layout_duration);
        }
        let (t_med, t_p95) = median_p95(totals);
        let (l_med, l_p95) = median_p95(layouts);
        eprintln!(
            "MEASURE layout {name}: total_med={t_med:?} total_p95={t_p95:?} layout_med={l_med:?} layout_p95={l_p95:?}"
        );
    }
}

// --- Typography baseline (KPA-II.3) ------------------------------------------
// Supported workloads only: complex-script shaping is reported
// as unsupported (no bidi/RTL/Arabic/Indic in the current
// engine), never rendered-and-called-correct.

fn text_view(lines: &[String]) -> View {
    let mut col = Column::new().spacing(2);
    for line in lines {
        col = col.child(Text::new(line.clone()).build());
    }
    col.build()
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_typography_baseline() {
    let repeated = |s: &str, n: usize| -> Vec<String> { (0..n).map(|_| s.to_string()).collect() };
    let workloads: Vec<(&str, Vec<String>)> = vec![
        ("latin-ascii-x50", repeated("The quick brown fox jumps over the lazy dog 0123456789.", 50)),
        ("latin-accents-x50", repeated("El veloz murciélago hindú comía feliz cardillo y kiwi. ¡Qué éxito!", 50)),
        ("combining-marks-x50", repeated("e\u{301} o\u{308} n\u{303} a\u{300} c\u{327} — grapheme integrity check.", 50)),
        ("multiline-paragraph", vec![
            "Kairux layout wraps long paragraphs by words and measures every line with the shared typography engine.".repeat(6),
            "Second paragraph with áéíóú ñ ¡¿ and the digits 0123456789 for coverage.".repeat(4),
        ]),
        ("mixed-cjk-systemfont-x20", repeated("你好世界这是一个测试文本用于回退测量", 20)),
        ("arabic-unsupported-x20", repeated("مرحبا بالعالم هذا اختبار", 20)),
    ];
    for (name, lines) in &workloads {
        let view = text_view(lines);
        // Cold: fresh frame (font parse + glyph cache cold).
        let mut cold_frame = Frame::new(480, 800, Color(244, 244, 248)).unwrap();
        let started = Instant::now();
        cold_frame.render(&view).unwrap();
        let cold_total = started.elapsed();
        let cold_layout = cold_frame.frame_stats().layout_duration;
        // Warm: median layout over repeated renders (alternating
        // two texts to defeat whole-frame reuse).
        let mut frame = Frame::new(480, 800, Color(244, 244, 248)).unwrap();
        frame.render(&view).unwrap();
        let mut layouts = Vec::new();
        let mut totals = Vec::new();
        for i in 0..20 {
            let v = if i % 2 == 0 {
                text_view(lines)
            } else {
                let mut alt = lines.clone();
                if let Some(first) = alt.first_mut() {
                    first.push(' ');
                }
                text_view(&alt)
            };
            let started = Instant::now();
            frame.render(&v).unwrap();
            totals.push(started.elapsed());
            layouts.push(frame.frame_stats().layout_duration);
        }
        let (t_med, _) = median_p95(totals);
        let (l_med, _) = median_p95(layouts);
        let glyph = frame.typography().cache_stats();
        eprintln!(
            "MEASURE typo {name}: cold_total={cold_total:?} cold_layout={cold_layout:?} warm_total_med={t_med:?} warm_layout_med={l_med:?} glyph_hits={} misses={} entries={} used_bytes={}",
            glyph.hits, glyph.misses, glyph.entries, glyph.used_bytes
        );
    }

    // Font discovery (system dirs) + cold resolution timing.
    let started = Instant::now();
    let mut manager = kairux::typography::FontManager::new();
    let discovered = manager.discover_system_fonts().unwrap_or(0);
    eprintln!(
        "MEASURE typo discovery: faces={discovered} elapsed={:?}",
        started.elapsed()
    );
}

// --- Scroll reuse production path (KPA-II.4B) --------------------------------
// Measures the integrated Frame scroll-blit on the card workload:
// exactness vs fresh full renders plus blit-frame timings.

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_scroll_blit_prototype() {
    let theme = MaterialTheme::light();
    let bg = Color(244, 244, 248);
    const W: usize = 480;
    const H: usize = 800;
    let shifted = |offset: f32| -> View {
        let mut col = Column::new().spacing(12);
        for n in 0..12 {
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
                                LinearProgressIndicator::new(0.42)
                                    .progress_color(theme.colors.primary)
                                    .track_color(theme.colors.primary_container)
                                    .build(),
                            )
                            .build(),
                        )
                        .child(
                            Text::new("42%")
                                .style(theme.typography.supporting)
                                .color(theme.colors.on_surface_variant)
                                .build(),
                        )
                        .build(),
                )
                .build();
            col = col.child(Card::new().themed(&theme).child(content).build());
        }
        Transform::new()
            .translation(0.0, -offset)
            .child(col.build())
            .build()
    };
    let reference = |offset: f32| -> Vec<Color> {
        let mut frame = Frame::new(W, H, bg).unwrap();
        frame.render(&shifted(offset)).unwrap();
        frame.pixels().to_vec()
    };

    // Production sequence: blit frames after the first.
    let mut frame = Frame::new(W, H, bg).unwrap();
    let (mut totals, mut rasters, mut blit_frames) = (Vec::new(), Vec::new(), 0usize);
    for step in 0..30usize {
        let offset = (step as f32) * 37.0;
        frame.render(&shifted(offset)).unwrap();
        let stats = frame.frame_stats();
        if stats.scroll_blit {
            blit_frames += 1;
            totals.push(stats.total_duration);
            rasters.push(stats.raster_duration);
        }
        let reference = reference(offset);
        let diff = frame
            .pixels()
            .iter()
            .zip(reference.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(diff, 0, "step {step} offset {offset} must be exact");
    }
    let (t_med, t_p95) = median_p95(totals.clone());
    let (r_med, r_p95) = median_p95(rasters);
    eprintln!(
        "MEASURE scroll-blit production: frames={} blit_frames={blit_frames} total_med={t_med:?} total_p95={t_p95:?} raster_med={r_med:?} raster_p95={r_p95:?}",
        totals.len()
    );

    // Full-render baseline on the same sequence (fresh frames).
    let (mut full_totals, mut full_rasters) = (Vec::new(), Vec::new());
    for step in 0..30usize {
        let offset = (step as f32) * 37.0;
        let mut fresh = Frame::new(W, H, bg).unwrap();
        let started = Instant::now();
        fresh.render(&shifted(offset)).unwrap();
        full_totals.push(started.elapsed());
        full_rasters.push(fresh.frame_stats().raster_duration);
    }
    let (ft_med, ft_p95) = median_p95(full_totals);
    let (fr_med, fr_p95) = median_p95(full_rasters);
    eprintln!(
        "MEASURE scroll-blit baseline-full: total_med={ft_med:?} total_p95={ft_p95:?} raster_med={fr_med:?} raster_p95={fr_p95:?}"
    );
}

// --- Primitive workloads (KPA-II.5) ------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum PrimKind {
    Circles,
    Ellipses,
    LinesH,
    LinesV,
    LinesDiag,
}

struct PrimScene {
    prim: PrimKind,
    count: usize,
    shift: f32,
}

impl CustomPaint for PrimScene {
    fn measure(&self) -> (usize, usize) {
        (480, 800)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        let solid = Paint::solid(Color(40, 110, 220));
        let stroke = Paint {
            style: kairux::PaintStyle::Stroke,
            stroke_width: 3.0,
            ..Paint::solid(Color(30, 30, 30))
        };
        let cols = 24usize;
        for i in 0..self.count {
            let gx = (i % cols) as f32;
            let gy = (i / cols) as f32;
            let x = 16.0 + gx * 19.0 + self.shift;
            let y = 16.0 + gy * 19.0 + self.shift;
            match self.prim {
                PrimKind::Circles => canvas.draw_circle(Point::new(x, y), 6.0, &solid),
                PrimKind::Ellipses => canvas.draw_ellipse(Point::new(x, y), 8.0, 4.0, &solid),
                PrimKind::LinesH => {
                    canvas.draw_line(Point::new(x - 8.0, y), Point::new(x + 8.0, y), &stroke)
                }
                PrimKind::LinesV => {
                    canvas.draw_line(Point::new(x, y - 8.0), Point::new(x, y + 8.0), &stroke)
                }
                PrimKind::LinesDiag => canvas.draw_line(
                    Point::new(x - 6.0, y - 6.0),
                    Point::new(x + 6.0, y + 6.0),
                    &stroke,
                ),
            }
        }
    }
}

#[test]
#[ignore = "measurement harness: run --release --ignored --nocapture"]
fn measure_primitives() {
    let bg = Color(244, 244, 248);
    for (name, prim, count) in [
        ("circles-1000", PrimKind::Circles, 1000usize),
        ("circles-10000", PrimKind::Circles, 10000),
        ("ellipses-1000", PrimKind::Ellipses, 1000),
        ("linesH-1000", PrimKind::LinesH, 1000),
        ("linesV-1000", PrimKind::LinesV, 1000),
        ("linesDiag-1000", PrimKind::LinesDiag, 1000),
    ] {
        let mut frame = Frame::new(480, 800, bg).unwrap();
        let (mut totals, mut rasters, mut comps) = (Vec::new(), Vec::new(), Vec::new());
        for i in 0..20 {
            let view = Custom::from_paint(PrimScene {
                prim,
                count,
                shift: if i % 2 == 0 { 0.0 } else { 1.0 },
            })
            .build();
            let started = Instant::now();
            frame.render(&view).unwrap();
            totals.push(started.elapsed());
            let stats = frame.frame_stats();
            rasters.push(stats.raster_duration);
            comps.push(stats.composition_duration);
        }
        let (t_med, t_p95) = median_p95(totals);
        let (r_med, r_p95) = median_p95(rasters);
        let (c_med, _) = median_p95(comps);
        eprintln!(
            "MEASURE prim {name}: total_med={t_med:?} total_p95={t_p95:?} raster_med={r_med:?} raster_p95={r_p95:?} comp_med={c_med:?} commands={} list_bytes={}",
            frame.frame_stats().draw_commands,
            frame.frame_stats().display_list_bytes
        );
    }
}
