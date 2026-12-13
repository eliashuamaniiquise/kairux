//! Phase 07H.2: layout constraints, SafeArea, debug
//! overflow inspector, LayoutBuilder, Wrap/Stack.

use kairux::app::{AppConfig, Application};
use kairux::gallery::{GalleryApp, GalleryScreen};
use kairux::material::MaterialTheme;
use kairux::runtime::Runtime;
use kairux::widgets::{
    AccessibilityRole, BuildContext, Button, Column, Expanded, Flexible, LayoutBuilder, Positioned,
    Row, SafeArea, SemanticsDesc, SizedBox, Stack, WidgetKey, WindowInsets, Wrap,
};
use kairux::{
    BoxConstraints, ButtonId, Color, EdgePadding, Frame, LayoutDebugConfig, OverflowAxis,
    OverflowPolicy, ScrollId, VerticalScroll, View,
};

const CLEAR: Color = Color(0, 0, 0);
const RED: Color = Color(200, 30, 30);
const GREEN: Color = Color(30, 200, 30);
const BLUE: Color = Color(30, 30, 220);
const TRACK: Color = Color(120, 130, 160);
const YELLOW: Color = Color(255, 214, 0);
const BLACK: Color = Color(20, 20, 20);
const INK: Color = Color(255, 255, 255);

fn bx(color: Color, w: usize, h: usize) -> View {
    SizedBox::new().size(w, h).background(color).build()
}

fn labeled(color: Color, w: usize, h: usize, label: &str) -> View {
    bx(color, w, h)
        .semantics(SemanticsDesc::new(AccessibilityRole::Generic).label(label.to_string()))
}

fn px(frame: &Frame, x: usize, y: usize) -> Color {
    let (w, _) = frame.pixel_dimensions();
    frame.pixels()[y * w + x]
}

fn render(root: &View, w: usize, h: usize) -> Frame {
    let mut frame = Frame::new(w, h, CLEAR).unwrap();
    frame.render(root).unwrap();
    frame
}

fn render_debug(root: &View, w: usize, h: usize) -> Frame {
    let mut frame = Frame::new(w, h, CLEAR).unwrap();
    frame.set_layout_debug(LayoutDebugConfig {
        overflow: true,
        ..LayoutDebugConfig::none()
    });
    frame.render(root).unwrap();
    frame
}

#[test]
fn constraints_clamp_deflate_and_intrinsics() {
    let c = BoxConstraints::new(10, Some(100), 5, Some(50));
    assert_eq!(c.clamp_width(700), 100);
    assert_eq!(c.clamp_width(0), 10);
    assert_eq!(c.clamp_height(700), 50);
    let d = c.deflate(20, 10);
    assert_eq!(d.min_width, 0);
    assert_eq!(d.max_width, Some(80));
    assert_eq!(d.max_height, Some(40));
    // Exact size deflates to an exact smaller size.
    let exact = BoxConstraints::exact(100, 60).deflate(20, 20);
    assert!(exact.is_width_exact() && exact.is_height_exact());
    assert_eq!(exact.min_width, 80);

    // SafeArea minimums participate in intrinsic size.
    let frame = Frame::new(10, 10, CLEAR).unwrap();
    let safe = SafeArea::new(bx(GREEN, 20, 10))
        .minimum(EdgePadding::new(5, 7, 5, 3))
        .build();
    assert_eq!(frame.intrinsic_size(&safe).unwrap(), (30, 20));
    // ConstrainedBox clamps the measured size.
    let clamped = kairux::ConstrainedBox::new(BoxConstraints::max(34, 12))
        .child(bx(BLUE, 80, 20))
        .build();
    assert_eq!(frame.intrinsic_size(&clamped).unwrap(), (34, 12));
}

#[test]
fn flexible_loose_keeps_measured_size_tight_fills() {
    // Row 100 wide: fixed 10 + two flex(1) shares of 35.
    // Loose keeps 10px at the start of its share; tight
    // fills the whole share.
    let root = Row::new()
        .child(Flexible::new(bx(RED, 10, 10)).loose())
        .child(bx(GREEN, 10, 10))
        .child(Flexible::new(bx(BLUE, 10, 10)))
        .build();
    let frame = render(&root, 100, 20);
    assert_eq!(px(&frame, 5, 5), RED); // loose child at its start
    assert_eq!(px(&frame, 20, 5), CLEAR); // reserved remainder stays empty
    assert_eq!(px(&frame, 50, 5), GREEN); // fixed sibling after the share
    assert_eq!(px(&frame, 90, 5), BLUE); // tight child fills to the edge
}

#[test]
fn safe_area_minimums_per_side() {
    // Only the top side is enabled with a 22px minimum:
    // the child starts at y=22, other sides stay flush.
    let root = SafeArea::new(bx(GREEN, 20, 10))
        .minimum(EdgePadding::new(0, 22, 0, 0))
        .left(false)
        .right(false)
        .bottom(false)
        .build();
    let frame = render(&root, 60, 60);
    assert_eq!(px(&frame, 2, 2), CLEAR);
    assert_eq!(px(&frame, 2, 25), GREEN);
    assert_eq!(px(&frame, 25, 25), CLEAR);
}

#[test]
fn safe_area_nested_insets_consumed_once() {
    // Frame reports a 30px top inset. Outer SafeArea
    // consumes it; inner adds only its 5px minimum, so
    // the child starts at y=35 (not 65, not 30).
    let root =
        SafeArea::new(SafeArea::new(bx(GREEN, 20, 10)).minimum(EdgePadding::new(0, 5, 0, 0)))
            .build();
    let mut frame = Frame::new(60, 90, CLEAR).unwrap();
    frame.set_safe_insets(WindowInsets {
        top: 30.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    });
    frame.render(&root).unwrap();
    assert_eq!(px(&frame, 2, 32), CLEAR);
    assert_eq!(px(&frame, 2, 37), GREEN);
}

#[test]
fn safe_area_density_scales_insets() {
    // At density 2 the 10 logical px top inset is 20
    // physical px: the child starts at physical y=20.
    let root = SafeArea::new(bx(GREEN, 20, 10)).build();
    let mut frame = Frame::new(60, 60, CLEAR).unwrap();
    frame.resize_with_density_f32(60, 60, 2.0).unwrap();
    frame.set_safe_insets(WindowInsets {
        top: 10.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    });
    frame.render(&root).unwrap();
    assert_eq!(px(&frame, 2, 15), CLEAR);
    assert_eq!(px(&frame, 2, 25), GREEN);
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("layout-debug", name)
}

/// App: a SafeArea (bottoms) band over a green box, then
/// a blue box below it. The keyboard scenario moves the
/// blue box by the bottom safe padding.
struct SafeApp;

impl Application for SafeApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, _ctx: &mut BuildContext) -> View {
        Column::new()
            .child(
                SafeArea::new(bx(GREEN, 10, 10))
                    .minimum(EdgePadding::ZERO)
                    .vertical(false)
                    .horizontal(false)
                    .bottom(true)
                    .background(TRACK),
            )
            .child(bx(BLUE, 10, 10))
            .build()
    }
}

fn safe_runtime() -> Runtime<SafeApp> {
    let cfg: AppConfig = "width = 100\nheight = 200\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap();
    Runtime::new(cfg, SafeApp).unwrap()
}

#[test]
fn safe_area_keyboard_overlay_vs_adjust_resize() {
    // Overlay keyboard: 80px of bottom occlusion inside
    // the frame; SafeArea pads the band by 80, pushing
    // the blue box to y=90.
    let mut runtime = safe_runtime();
    runtime.set_keyboard_occlusion(80.0);
    runtime.render().unwrap();
    let f = runtime.frame();
    assert_eq!(px(f, 5, 85), TRACK);
    assert_eq!(px(f, 5, 95), BLUE);

    // adjustResize host: the frame itself shrank to 120
    // and occlusion reports 0; no double reduction, the
    // blue box sits right below the green one at y=10.
    let mut runtime = safe_runtime();
    runtime.resize_physical_with_density(100, 120, 1.0).unwrap();
    runtime.set_keyboard_occlusion(0.0);
    runtime.render().unwrap();
    let f = runtime.frame();
    assert_eq!(px(f, 5, 15), BLUE);
    assert_ne!(px(f, 5, 85), BLUE);
    assert_ne!(px(f, 5, 85), TRACK);
}

#[test]
fn overflow_reports_stripes_and_amounts() {
    if !cfg!(debug_assertions) {
        return; // reports/stripes are debug-build only
    }
    // Vertical: 3x14px column in a 26px box spills 16px.
    let vertical = SizedBox::new()
        .size(40, 26)
        .background(TRACK)
        .child(
            Column::new()
                .child(bx(RED, 40, 14))
                .child(bx(GREEN, 40, 14))
                .child(bx(BLUE, 40, 14)),
        )
        .build();
    let frame = render_debug(&vertical, 80, 60);
    let reports = frame.overflow_reports();
    assert!(
        reports
            .iter()
            .any(|r| r.axis == OverflowAxis::Bottom && r.amount == 16),
        "expected a 16px bottom report, got {reports:?}"
    );
    // Hazard band on the column's bottom edge (y 26-8..26
    // at 16px spill): the top-left cell of the band is
    // yellow (row 0, col 0 of the checker).
    let cell = px(&frame, 2, 20);
    assert!(
        cell == YELLOW || cell == BLACK,
        "expected hazard cell, got {cell:?}"
    );

    // Horizontal: 3x30px row in a 50px box spills 40px.
    let horizontal = SizedBox::new()
        .size(50, 20)
        .background(TRACK)
        .child(
            Row::new()
                .child(bx(RED, 30, 10))
                .child(bx(GREEN, 30, 10))
                .child(bx(BLUE, 30, 10)),
        )
        .build();
    let frame = render_debug(&horizontal, 120, 40);
    assert!(
        frame
            .overflow_reports()
            .iter()
            .any(|r| r.axis == OverflowAxis::Right && r.amount == 40),
        "expected a 40px right report, got {:?}",
        frame.overflow_reports()
    );
}

fn overflow_tree(policy: OverflowPolicy) -> View {
    // The policy sits on the outer box: Clip cuts at its
    // rect (still reported), Allow opts the whole subtree
    // out of reporting.
    SizedBox::new()
        .size(40, 26)
        .background(TRACK)
        .overflow(policy)
        .child(
            Column::new()
                .child(bx(RED, 40, 14))
                .child(bx(GREEN, 40, 14))
                .child(bx(BLUE, 40, 14)),
        )
        .build()
}

#[test]
fn overflow_policies_clip_allow_visible() {
    // Clip: content is cut at the box edge; still reported.
    let clipped = render_debug(&overflow_tree(OverflowPolicy::Clip), 80, 60);
    let plain = render(&overflow_tree(OverflowPolicy::Clip), 80, 60);
    assert_eq!(px(&plain, 2, 30), CLEAR); // third band never paints
    assert_eq!(px(&plain, 2, 16), GREEN); // second band paints until the edge
    if cfg!(debug_assertions) {
        assert!(
            clipped
                .overflow_reports()
                .iter()
                .any(|r| r.axis == OverflowAxis::Bottom),
            "clipped overflow must still be reported"
        );
    }

    // Allow: never reported (subtree-wide), and paints
    // exactly like Visible — the Box's own bounds clip
    // still applies; Allow only opts out of reporting.
    let allowed = render_debug(&overflow_tree(OverflowPolicy::Allow), 80, 60);
    assert!(allowed.overflow_reports().is_empty());
    let visible_plain = render(&overflow_tree(OverflowPolicy::Visible), 80, 60);
    assert_eq!(allowed.pixels(), visible_plain.pixels());
}

#[test]
fn scrollable_content_is_not_overflow() {
    let root =
        Column::new()
            .child(VerticalScroll::new(ScrollId(9)).flex(1).child(
                Column::new().children((0..10).map(|_| bx(RED, 40, 20)).collect::<Vec<_>>()),
            ))
            .build();
    let frame = render_debug(&root, 100, 60);
    assert!(
        frame.overflow_reports().is_empty(),
        "scroll content must not report: {:?}",
        frame.overflow_reports()
    );
}

#[test]
fn inspector_does_not_change_hit_testing_or_semantics() {
    let root = Column::new()
        .child(Button::new("Hit me").id(ButtonId(77)))
        .build();
    let mut plain = Frame::new(160, 80, CLEAR).unwrap();
    plain.render(&root).unwrap();
    let plain_semantics: Vec<_> = plain
        .semantics_nodes()
        .iter()
        .map(|n| (n.label.clone(), n.bounds, n.button_id))
        .collect();

    let mut dbg = Frame::new(160, 80, CLEAR).unwrap();
    dbg.set_layout_debug(LayoutDebugConfig::full());
    dbg.render(&root).unwrap();
    let dbg_semantics: Vec<_> = dbg
        .semantics_nodes()
        .iter()
        .map(|n| (n.label.clone(), n.bounds, n.button_id))
        .collect();
    assert_eq!(plain_semantics, dbg_semantics);
    // The button still hit-tests at its center with the
    // full inspector on (stripes are paint-only).
    let (w, h) = dbg.dimensions();
    let mut hit = None;
    'outer: for y in 0..h {
        for x in 0..w {
            dbg.pointer_down(x, y);
            if dbg.pressed_button() == Some(ButtonId(77)) {
                hit = Some((x, y));
                break 'outer;
            }
        }
    }
    assert!(hit.is_some(), "button must stay hittable with debug on");
}

#[test]
fn release_build_has_no_inspector_stripes() {
    // In debug builds the hazard stripes change pixels;
    // in release the identical scene must render
    // pixel-for-pixel the same with the inspector on.
    let root = overflow_tree(OverflowPolicy::Visible);
    let on = render_debug(&root, 80, 60);
    let off = render(&root, 80, 60);
    let differ = on.pixels() != off.pixels();
    assert_eq!(
        differ,
        cfg!(debug_assertions),
        "stripes must exist only in debug builds"
    );
}

/// App: LayoutBuilder under a 120px cap (column) or free
/// at the page width (row).
struct LbApp {
    constrained: bool,
}

impl Application for LbApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let inner = LayoutBuilder::new(key("lb"), |c: BoxConstraints| {
            if c.max_width.is_some_and(|w| w < 200) {
                Column::new()
                    .child(labeled(RED, 30, 12, "one"))
                    .child(labeled(GREEN, 30, 12, "two"))
                    .build()
            } else {
                Row::new()
                    .child(labeled(RED, 30, 12, "one"))
                    .child(labeled(GREEN, 30, 12, "two"))
                    .build()
            }
        })
        .build_with_context(ctx);
        if self.constrained {
            kairux::ConstrainedBox::new(BoxConstraints::max(120, 90))
                .child(inner)
                .build()
        } else {
            inner
        }
    }
}

fn lb_bounds(runtime: &Runtime<LbApp>, label: &str) -> (f32, f32, f32, f32) {
    runtime
        .semantics_tree()
        .iter()
        .find(|n| n.label.as_deref() == Some(label))
        .map(|n| n.bounds)
        .unwrap_or_else(|| panic!("label {label} missing"))
}

#[test]
fn layout_builder_uses_local_constraints_not_viewport() {
    let cfg = || -> AppConfig {
        "width = 400\nheight = 200\ntheme = light\nfont = roboto\nbackend = cpu"
            .parse()
            .unwrap()
    };
    // Viewport is 400 wide, but the builder sits in a
    // 120px cap: it must stack (local), not row (viewport).
    let mut runtime = Runtime::new(cfg(), LbApp { constrained: true }).unwrap();
    runtime.render().unwrap();
    let one = lb_bounds(&runtime, "one");
    let two = lb_bounds(&runtime, "two");
    assert_eq!(one.0, two.0, "stacked children share x");
    assert!(two.1 > one.1, "stacked children differ in y");

    // Without the cap the same builder rows at 400px.
    let mut runtime = Runtime::new(cfg(), LbApp { constrained: false }).unwrap();
    runtime.render().unwrap();
    let one = lb_bounds(&runtime, "one");
    let two = lb_bounds(&runtime, "two");
    assert_eq!(one.1, two.1, "row children share y");
    assert!(two.0 > one.0, "row children differ in x");
}

#[test]
fn wrap_packs_lines_and_stack_positions() {
    let root = Wrap::new()
        .spacing(6)
        .child(bx(RED, 40, 10))
        .child(bx(GREEN, 40, 10))
        .child(bx(BLUE, 40, 10))
        .child(bx(RED, 40, 10))
        .build();
    let frame = render(&root, 100, 40);
    // Line 1: RED (0..40) + GREEN (46..86). Line 2 at y=16.
    assert_eq!(px(&frame, 50, 5), GREEN);
    assert_eq!(px(&frame, 5, 20), BLUE);
    assert_eq!(px(&frame, 95, 5), CLEAR);

    // The SizedBox pins the stack to its base size (as a
    // root the stack would take the whole frame rect).
    let root = SizedBox::new()
        .size(100, 60)
        .child(
            Stack::new()
                .child(bx(TRACK, 100, 60))
                .child(Positioned::new(bx(RED, 20, 10)).right(5).bottom(5))
                .child(Positioned::new(bx(GREEN, 20, 10)).left(5).top(5)),
        )
        .build();
    let frame = render(&root, 120, 80);
    // RED anchored right/bottom: (75..95, 45..55).
    assert_eq!(px(&frame, 76, 46), RED);
    assert_eq!(px(&frame, 74, 46), TRACK);
    // GREEN anchored left/top: (5..25, 5..15).
    assert_eq!(px(&frame, 6, 6), GREEN);
}

/// App: stateful counter inside a SafeArea, to prove
/// insets changes preserve claimed state.
struct CounterApp;

impl Application for CounterApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let count_key = key("count");
        let count = {
            let state = ctx.state::<u32>(&count_key, || 0u32);
            *state
        };
        ctx.bind_button(ButtonId(42), count_key, |state: &mut u32| {
            *state += 1;
            true
        });
        SafeArea::new(Button::new(format!("count={count}")).id(ButtonId(42))).build()
    }
}

#[test]
fn safe_area_inset_change_preserves_state() {
    let cfg: AppConfig = "width = 200\nheight = 120\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap();
    let mut runtime = Runtime::new(cfg, CounterApp).unwrap();
    runtime.render().unwrap();
    let find = |runtime: &Runtime<CounterApp>| {
        runtime
            .semantics_tree()
            .iter()
            .find(|n| n.button_id == Some(ButtonId(42)))
            .map(|n| (n.label.clone(), n.bounds))
    };
    let (label, bounds) = find(&runtime).expect("counter button");
    assert_eq!(label.as_deref(), Some("count=0"));
    let (cx, cy) = (
        (bounds.0 + bounds.2 / 2.0) as usize,
        (bounds.1 + bounds.3 / 2.0) as usize,
    );
    runtime.pointer_down(cx, cy);
    runtime.pointer_up(cx, cy);
    runtime.render().unwrap();
    let (label, _) = find(&runtime).expect("counter button");
    assert_eq!(label.as_deref(), Some("count=1"));

    // Installing unconsumed insets rebuilds the layout
    // (button moves down) but keeps the claimed state.
    runtime.set_consumed_insets(WindowInsets::ZERO);
    runtime.set_window_insets(WindowInsets {
        top: 24.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    });
    runtime.rebuild().unwrap();
    runtime.render().unwrap();
    let (label, moved) = find(&runtime).expect("counter button");
    assert_eq!(label.as_deref(), Some("count=1"));
    assert!(
        moved.1 >= bounds.1 + 20.0,
        "button should move below the 24px top inset: {bounds:?} -> {moved:?}"
    );
}

#[test]
fn nested_scroll_chains_the_unconsumed_remainder() {
    // GST-04 (M00.1): the inner region absorbs 70px of a
    // 100px delta (its max), the remaining 30px must move
    // the outer region instead of being discarded.
    let root = Column::new()
        .child(
            VerticalScroll::new(ScrollId(61)).flex(1).child(
                Column::new()
                    .child(
                        SizedBox::new().size(40, 30).child(
                            VerticalScroll::new(ScrollId(62)).child(
                                Column::new()
                                    .children((0..5).map(|_| bx(RED, 40, 20)).collect::<Vec<_>>()),
                            ),
                        ),
                    )
                    .child(bx(BLUE, 40, 170)),
            ),
        )
        .build();
    let mut frame = render(&root, 100, 60);
    assert!(frame.scroll_vertical(20, 15, 100));
    assert_eq!(frame.scroll_offset(ScrollId(62)), 70);
    assert_eq!(frame.scroll_offset(ScrollId(61)), 30);
}

#[test]
fn length_percent_fill_and_minmax_resolve_in_layout() {
    use kairux::Length;

    // Percent of the bounded parent allotment (200px).
    let root = SizedBox::new()
        .size(200, 50)
        .child(labeled(GREEN, 10, 10, "p50").width(Length::percent(0.5)))
        .build();
    let frame = render(&root, 200, 60);
    let node = frame
        .semantics_nodes()
        .iter()
        .find(|n| n.label.as_deref() == Some("p50"))
        .expect("percent child semantics");
    assert_eq!(node.bounds.2, 100.0);

    // Fill in a Row weighs as tight flex 1: fixed sibling
    // keeps 20px, fill child takes the remaining 100px.
    let root = Row::new()
        .child(bx(RED, 20, 10).width(Length::Fill))
        .child(bx(BLUE, 20, 10))
        .build();
    let frame = render(&root, 120, 20);
    assert_eq!(px(&frame, 50, 5), RED);
    assert_eq!(px(&frame, 110, 5), BLUE);

    // Fractional fixed sizes round half away from zero.
    let root = labeled(GREEN, 10, 10, "frac").width(Length::fixed(10.6));
    let frame = render(&root, 40, 20);
    let node = frame
        .semantics_nodes()
        .iter()
        .find(|n| n.label.as_deref() == Some("frac"))
        .expect("frac semantics");
    assert_eq!(node.bounds.2, 11.0);

    // Min wins over max on conflict (BoxConstraints rule).
    let root = labeled(GREEN, 10, 10, "clamp")
        .min_width(Length::fixed(30.0))
        .max_width(Length::fixed(20.0));
    let frame = render(&root, 80, 20);
    let node = frame
        .semantics_nodes()
        .iter()
        .find(|n| n.label.as_deref() == Some("clamp"))
        .expect("clamp semantics");
    assert_eq!(node.bounds.2, 30.0);
}

#[test]
fn zero_bound_is_not_unbounded_in_flex_share() {
    // LAY-02 (M03): an exhausted flex pool measures the
    // share as real zero, not as the old unbounded probe.
    static RGB: [u8; 3000] = [200u8; 3000];
    let root = Row::new()
        .child(bx(RED, 100, 10))
        .child(Expanded::new(
            kairux::widgets::RgbImage::new(&RGB, 100, 10)
                .unwrap()
                .cover(100, 10)
                .semantics_label("img"),
        ))
        .build();
    let frame = render(&root, 100, 20);
    // A zero-width node intersects nothing, so the
    // compositor collects no semantics for it. Before the
    // LAY-02 fix the share measured unbounded (100px) and
    // the node was collected with a nonzero width.
    let node = frame
        .semantics_nodes()
        .iter()
        .find(|n| n.label.as_deref() == Some("img"));
    assert!(
        node.is_none(),
        "pool-exhausted share must measure zero, got semantics node {node:?}"
    );
}

#[test]
fn flex_minimum_wins_over_share() {
    // LAY-01/09 (M03): a flex child's minimum beats its
    // computed share (overflow is reported, never hidden
    // by shrinking the minimum).
    let root = Column::new()
        .child(bx(RED, 10, 60))
        .child(Expanded::new(
            labeled(GREEN, 10, 10, "minflex").min_height(50),
        ))
        .build();
    let frame = render(&root, 40, 100);
    let node = frame
        .semantics_nodes()
        .iter()
        .find(|n| n.label.as_deref() == Some("minflex"))
        .expect("minflex semantics");
    assert_eq!(node.bounds.3, 50.0);
}

struct MinCaptureApp {
    captured: std::sync::Arc<std::sync::Mutex<Option<BoxConstraints>>>,
}

impl Application for MinCaptureApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let captured = self.captured.clone();
        kairux::ConstrainedBox::new(BoxConstraints::new(0, None, 33, None))
            .child(
                LayoutBuilder::new(key("mincap"), move |c: BoxConstraints| {
                    *captured.lock().unwrap() = Some(c);
                    bx(GREEN, 10, 10)
                })
                .build_with_context(ctx),
            )
            .build()
    }
}

#[test]
fn minimums_propagate_into_layout_builder_constraints() {
    // LAY-01 (M03): minimums are part of the local
    // constraints a LayoutBuilder is measured with (they
    // previously always arrived as 0).
    let captured = std::sync::Arc::new(std::sync::Mutex::new(None));
    let cfg: AppConfig = "width = 200\nheight = 120\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap();
    let mut runtime = Runtime::new(
        cfg,
        MinCaptureApp {
            captured: captured.clone(),
        },
    )
    .unwrap();
    runtime.render().unwrap();
    let constraints = captured.lock().unwrap().expect("builder closure ran");
    assert_eq!(constraints.min_height, 33);
}

#[test]
fn paint_wraps_at_measured_width_not_arranged() {
    // LAY-15 (M03): text measured wrapped at 50px inside a
    // SizedBox must paint with those breaks even when a
    // flex allotment arranges the box wider (Box keeps the
    // measured size, but the Text node itself is arranged
    // at the full inner width — paint must not re-wrap).
    use kairux::widgets::Text;

    let root = Row::new()
        .child(Expanded::new(
            SizedBox::new().size(50, 60).child(
                Text::new("aaaa bbbb cccc dddd eeee ffff")
                    .color(INK)
                    .wrap(kairux::TextWrap::Word),
            ),
        ))
        .build();
    let frame = render(&root, 220, 70);
    // Second wrapped line lives below the first (~y>=18)
    // and inside the measured 50px column.
    let second_line_ink = (18..70).any(|y| (0..50).any(|x| px(&frame, x, y) == INK));
    assert!(second_line_ink, "painted breaks must match measured breaks");
}

#[test]
fn inspector_reports_constraint_overflow_when_parent_grows() {
    // LAY-04 (M03): a stretch Column adopts the child's
    // natural width (allocated == measured), hiding the
    // spill from allocated-based detection. Comparing
    // against the offered constraints (frame width) finds it.
    if !cfg!(debug_assertions) {
        return;
    }
    let root = Column::new().stretch().child(bx(RED, 500, 10)).build();
    let frame = render_debug(&root, 100, 40);
    assert!(
        frame
            .overflow_reports()
            .iter()
            .any(|r| r.axis == OverflowAxis::Right && r.amount == 400),
        "expected 400px right spill vs offered width, got {:?}",
        frame.overflow_reports()
    );
}

#[test]
fn zero_height_scroll_is_reported() {
    // LAY-07 (M03): a Scroll without flex/height arranges
    // to zero height and renders nothing — the inspector
    // flags it instead of staying silent.
    if !cfg!(debug_assertions) {
        return;
    }
    let root =
        SizedBox::new()
            .size(100, 60)
            .child(Column::new().child(VerticalScroll::new(ScrollId(71)).child(
                Column::new().children((0..5).map(|_| bx(RED, 40, 20)).collect::<Vec<_>>()),
            )))
            .build();
    let frame = render_debug(&root, 100, 60);
    assert!(
        frame
            .overflow_reports()
            .iter()
            .any(|r| r.kind == "VerticalScroll" && r.axis == OverflowAxis::Bottom),
        "expected zero-height scroll report, got {:?}",
        frame.overflow_reports()
    );
}

#[test]
fn overlay_layers_do_not_count_toward_stack_extent() {
    // LAY-06 (M03): positioned layers above the base are
    // exempt by design; only the base defines the extent.
    if !cfg!(debug_assertions) {
        return;
    }
    let root = SizedBox::new()
        .size(60, 60)
        .child(
            Stack::new()
                .child(bx(TRACK, 50, 50))
                .child(Positioned::new(bx(RED, 200, 10)).right(0).top(0)),
        )
        .build();
    let frame = render_debug(&root, 80, 80);
    assert!(
        frame.overflow_reports().is_empty(),
        "overlay layer spill must not report: {:?}",
        frame.overflow_reports()
    );
}

struct DupBuilderApp;

impl Application for DupBuilderApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let dup = || LayoutBuilder::new(key("dup"), |_c: BoxConstraints| bx(GREEN, 10, 10));
        Column::new()
            .child_ctx(ctx, dup())
            .child_ctx(ctx, dup())
            .build()
    }
}

#[test]
fn duplicate_layout_builder_key_fails_the_build() {
    // RT-13 (M03): duplicate builder keys are a build
    // error (recorded like DuplicateKey for state), not a
    // silent last-wins.
    let cfg: AppConfig = "width = 200\nheight = 120\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap();
    assert!(Runtime::new(cfg, DupBuilderApp).is_err());
}

struct FlipBuilderApp {
    calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Application for FlipBuilderApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let calls = self.calls.clone();
        Column::new()
            .child_ctx(
                ctx,
                LayoutBuilder::new(key("flip"), move |_c: BoxConstraints| {
                    let n = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let w = if n.is_multiple_of(2) { 50 } else { 150 };
                    labeled(GREEN, w, 10, "flip")
                }),
            )
            .build()
    }
}

#[test]
fn oscillating_builder_terminates_within_correction_bound() {
    // RT-12 (M03): a builder whose choice flips every call
    // cannot converge; the runtime must stop after the
    // correction bound and still present a frame.
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let cfg: AppConfig = "width = 200\nheight = 120\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap();
    let mut runtime = Runtime::new(
        cfg,
        FlipBuilderApp {
            calls: calls.clone(),
        },
    )
    .unwrap();
    runtime.render().unwrap();
    let n = calls.load(std::sync::atomic::Ordering::SeqCst);
    assert!(n <= 6, "closure calls must stay bounded, got {n}");
    let node = runtime
        .semantics_tree()
        .iter()
        .find(|x| x.label.as_deref() == Some("flip"))
        .expect("flip semantics");
    assert!(
        node.bounds.2 == 50.0 || node.bounds.2 == 150.0,
        "final width must be one of the two choices, got {}",
        node.bounds.2
    );
}

struct VirtualHeightApp {
    flex: bool,
    built: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl Application for VirtualHeightApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let built = self.built.clone();
        let mut list = kairux::VirtualList::new(key("vl"), ScrollId(88))
            .item_count(100)
            .item_height(20)
            .item_builder(move |index, _ctx| {
                built.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                bx(GREEN, 40, 20).semantics(
                    kairux::SemanticsDesc::new(kairux::AccessibilityRole::ListItem)
                        .label(index.to_string()),
                )
            });
        if self.flex {
            list = list.flex(1);
        }
        Column::new().child_ctx(ctx, list).build()
    }
}

#[test]
fn virtual_list_height_follows_flex_allotment() {
    // LAY-16 (M03): a flex VirtualList takes its measured
    // allotment (180px frame) instead of the 320 default;
    // a non-flex one keeps 320.
    use kairux::AccessibilityRole;
    let cfg = || -> AppConfig {
        "width = 200\nheight = 180\ntheme = light\nfont = roboto\nbackend = cpu"
            .parse()
            .unwrap()
    };

    let built = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut runtime = Runtime::new(
        cfg(),
        VirtualHeightApp {
            flex: true,
            built: built.clone(),
        },
    )
    .unwrap();
    runtime.render().unwrap();
    let list_node = runtime
        .semantics_tree()
        .iter()
        .find(|n| n.role == AccessibilityRole::List)
        .expect("list semantics");
    assert_eq!(list_node.bounds.3, 180.0, "flex list takes the allotment");
    let calls = built.load(std::sync::atomic::Ordering::SeqCst);
    // Two build passes (initial + LayoutBuilder correction)
    // each build ~11 window rows (180/20 + overscan); the
    // 320 default would build ~18 per pass.
    assert!(calls <= 24, "window must stay bounded, built {calls} rows");

    let built_static = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut runtime = Runtime::new(
        cfg(),
        VirtualHeightApp {
            flex: false,
            built: built_static,
        },
    )
    .unwrap();
    runtime.render().unwrap();
    let list_node = runtime
        .semantics_tree()
        .iter()
        .find(|n| n.role == AccessibilityRole::List)
        .expect("list semantics");
    assert_eq!(
        list_node.bounds.3, 320.0,
        "non-flex list keeps the 320 default"
    );
}

#[test]
fn gallery_layout_screen_fits_viewport_widths() {
    // §8 matrix: the Layout screen (with its intentional
    // overflow demo at the left edge) never reports
    // overflow spilling past the viewport's right edge,
    // at every gallery width and both densities.
    if !cfg!(debug_assertions) {
        return; // reports only exist in debug builds
    }
    for width in [320usize, 393, 600, 840, 1280] {
        for density in [1.0f32, 2.75] {
            let cfg: AppConfig = format!(
                "width = {width}\nheight = 900\ntheme = light\nfont = roboto\nbackend = cpu"
            )
            .parse()
            .unwrap();
            let mut runtime =
                Runtime::new(cfg, GalleryApp::with_screen(GalleryScreen::Layout)).unwrap();
            let _ = runtime.resize_physical_with_density(
                (width as f32 * density).round() as usize,
                (900.0 * density).round() as usize,
                density,
            );
            runtime.set_layout_debug_config(LayoutDebugConfig {
                overflow: true,
                ..LayoutDebugConfig::none()
            });
            runtime.rebuild().unwrap();
            runtime.render().unwrap();
            let (logical_w, _) = runtime.dimensions();
            for report in runtime.overflow_reports() {
                let right = report.bounds.0 + report.bounds.2;
                assert!(
                    right <= logical_w as f32 + 1.0,
                    "width {width} density {density}: {} report ({:?} {:?}) spills past the viewport (right={right}, logical={logical_w})",
                    report.kind,
                    report.axis,
                    report.label,
                );
            }
        }
    }
}

#[test]
fn gallery_layout_screen_renders_at_all_widths() {
    // The same matrix without debug: every width renders
    // without error and produces a non-empty frame.
    for width in [320usize, 393, 600, 840, 1280] {
        for density in [1.0f32, 2.75] {
            let cfg: AppConfig = format!(
                "width = {width}\nheight = 900\ntheme = light\nfont = roboto\nbackend = cpu"
            )
            .parse()
            .unwrap();
            let mut runtime =
                Runtime::new(cfg, GalleryApp::with_screen(GalleryScreen::Layout)).unwrap();
            let _ = runtime.resize_physical_with_density(
                (width as f32 * density).round() as usize,
                (900.0 * density).round() as usize,
                density,
            );
            runtime.rebuild().unwrap();
            runtime.render().unwrap();
            assert!(
                runtime.frame().pixels().iter().any(|&p| p != CLEAR),
                "width {width} density {density} rendered an empty frame"
            );
        }
    }
}
