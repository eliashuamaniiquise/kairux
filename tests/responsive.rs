//! Phase 07C: breakpoints, viewport metrics (orientation,
//! insets, keyboard), adaptive layout with state
//! preservation across distribution changes, and long-word
//! wrapping.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, Runtime};
use kairux::widgets::{
    Breakpoints, BuildContext, Checkbox, Column, Expanded, Orientation, Row, SizeClass, Text,
    TextField, VerticalScroll, ViewportInfo, WidgetKey, WindowInsets,
};
use kairux::{ButtonId, Color, Frame, ScrollId, SizedBox, TextFieldState, TextWrap, View};

const RED: Color = Color(220, 40, 40);
const GREEN: Color = Color(40, 190, 60);
const INK: Color = Color(255, 255, 255);
const CLEAR: Color = Color(0, 0, 0);

fn config(width: usize, height: usize) -> AppConfig {
    format!("width = {width}\nheight = {height}\ntheme = light\nfont = roboto")
        .parse()
        .unwrap()
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("test-responsive", name)
}

#[test]
fn breakpoints_default_to_material3_and_sanitize_invalid() {
    let bp = Breakpoints::default();
    assert_eq!(bp.compact_max_width, 600.0);
    assert_eq!(bp.medium_max_width, 840.0);
    assert_eq!(bp.size_class(0.0), SizeClass::Compact);
    assert_eq!(bp.size_class(599.0), SizeClass::Compact);
    assert_eq!(bp.size_class(600.0), SizeClass::Medium);
    assert_eq!(bp.size_class(839.0), SizeClass::Medium);
    assert_eq!(bp.size_class(840.0), SizeClass::Expanded);
    assert_eq!(bp.size_class(f32::NAN), SizeClass::Compact);
    assert!(bp.at_least(840.0, SizeClass::Expanded));
    assert!(!bp.at_least(839.0, SizeClass::Expanded));

    let custom = Breakpoints::new(480.0, 720.0);
    assert_eq!(custom.size_class(500.0), SizeClass::Medium);
    assert_eq!(custom.size_class(719.0), SizeClass::Medium);
    assert_eq!(custom.size_class(720.0), SizeClass::Expanded);

    // Invalid bounds fall back per-bound; unordered pairs
    // fall back to the defaults as a whole.
    assert_eq!(
        Breakpoints::new(f32::NAN, 720.0),
        Breakpoints {
            compact_max_width: 600.0,
            medium_max_width: 720.0,
        }
    );
    assert_eq!(Breakpoints::new(900.0, 800.0), Breakpoints::default());
    assert_eq!(Breakpoints::new(-5.0, 0.0), Breakpoints::default());
}

#[test]
fn viewport_math_orientation_insets_and_keyboard() {
    let insets = WindowInsets {
        top: 24.0,
        left: 8.0,
        bottom: 16.0,
        right: 8.0,
    };
    // Frame 320x300 (drawable) -> window 336x340.
    let vp = ViewportInfo::from_frame(320.0, 300.0, 2.0, insets, false, 0.0);
    assert_eq!(vp.logical_width, 336.0);
    assert_eq!(vp.logical_height, 340.0);
    assert_eq!(vp.available_width(), 320.0);
    assert_eq!(vp.available_height(), 300.0);
    assert_eq!(vp.orientation(), Orientation::Portrait);
    assert!((vp.aspect_ratio() - 336.0 / 340.0).abs() < 1e-6);

    let landscape = ViewportInfo::from_frame(400.0, 300.0, 1.0, insets, true, 120.0);
    assert_eq!(landscape.orientation(), Orientation::Landscape);
    assert!(landscape.is_landscape());
    assert!(landscape.keyboard_visible);
    assert_eq!(
        landscape.visible_height(),
        180.0,
        "available 300 - occlusion 120"
    );

    // Square counts as portrait; degenerate inputs clean to 0.
    assert_eq!(
        ViewportInfo::new(100.0, 100.0, 1.0).orientation(),
        Orientation::Portrait
    );
    let zero = ViewportInfo::from_frame(-1.0, f32::NAN, 0.0, insets, false, -5.0);
    assert_eq!(zero.logical_width, insets.horizontal());
    assert_eq!(zero.density, 1.0);
    assert_eq!(zero.keyboard_height, 0.0);
    assert_eq!(zero.aspect_ratio(), 16.0 / 40.0);

    // Size classes read the available width, not the window width.
    let bp = Breakpoints::default();
    let phone = ViewportInfo::from_frame(393.0, 784.0, 2.75, insets, false, 0.0);
    assert_eq!(phone.size_class(&bp), SizeClass::Compact);
    let desktop = ViewportInfo::from_frame(900.0, 640.0, 1.0, WindowInsets::ZERO, false, 0.0);
    assert_eq!(desktop.size_class(&bp), SizeClass::Expanded);
}

#[test]
fn pick_size_class_selects_by_viewport() {
    let bp = Breakpoints::default();
    let compact = ViewportInfo::new(400.0, 800.0, 1.0);
    let medium = ViewportInfo::new(700.0, 800.0, 1.0);
    let expanded = ViewportInfo::new(1200.0, 800.0, 1.0);
    assert_eq!(kairux::pick_size_class(&compact, &bp, "c", "m", "e"), "c");
    assert_eq!(kairux::pick_size_class(&medium, &bp, "c", "m", "e"), "m");
    assert_eq!(kairux::pick_size_class(&expanded, &bp, "c", "m", "e"), "e");
}

struct CaptureApp {
    captured: Arc<Mutex<Option<ViewportInfo>>>,
}

impl Application for CaptureApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(_theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        *self.captured.lock().unwrap() = Some(ctx.viewport());
        Column::new().child(Text::new("x").color(INK)).build()
    }
}

#[test]
fn runtime_insets_and_keyboard_reach_builds() {
    let captured = Arc::new(Mutex::new(None));
    let app = CaptureApp {
        captured: captured.clone(),
    };
    let mut runtime = Runtime::new(config(320, 300), app).unwrap();
    runtime.set_window_insets(WindowInsets {
        top: 24.0,
        left: 8.0,
        bottom: 16.0,
        right: 8.0,
    });
    runtime.set_keyboard_occlusion(120.0);
    runtime.invalidate();
    runtime.flush().unwrap();

    let vp = captured.lock().unwrap().expect("viewport captured");
    assert_eq!(vp.logical_width, 336.0);
    assert_eq!(vp.logical_height, 340.0);
    assert_eq!(vp.available_width(), 320.0);
    assert_eq!(vp.available_height(), 300.0);
    assert!(vp.keyboard_visible);
    assert_eq!(vp.keyboard_height, 120.0);
    assert_eq!(vp.visible_height(), 180.0);
    assert_eq!(vp.insets.top, 24.0);
}

struct KeyboardBannerApp;

impl Application for KeyboardBannerApp {
    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let visible = ctx.viewport().keyboard_visible;
        let color = if visible { GREEN } else { RED };
        Column::new()
            .child(SizedBox::new().size(60, 30).background(color))
            .child(Text::new("banner").color(theme.colors.on_surface))
            .build()
    }

    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }
}

#[test]
fn keyboard_open_close_rebuilds_adaptive_layout() {
    let mut runtime = Runtime::new(config(320, 300), KeyboardBannerApp).unwrap();
    assert!(runtime.frame().pixels().iter().any(|&c| c == RED));
    assert!(!runtime.frame().pixels().iter().any(|&c| c == GREEN));

    runtime.rebuild_for_keyboard(true, Instant::now()).unwrap();
    assert!(runtime.frame().pixels().iter().any(|&c| c == GREEN));
    assert!(!runtime.frame().pixels().iter().any(|&c| c == RED));
    assert!(runtime.viewport().keyboard_visible);

    runtime.rebuild_for_keyboard(false, Instant::now()).unwrap();
    assert!(runtime.frame().pixels().iter().any(|&c| c == RED));
    assert!(!runtime.viewport().keyboard_visible);
}

fn find_point<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) -> (usize, usize) {
    let (width, height) = runtime.dimensions();
    for y in 0..height {
        for x in 0..width {
            runtime.pointer_down(x, y);
            if runtime.pressed_button() == Some(id) {
                runtime.pointer_cancel();
                return (x, y);
            }
        }
    }
    panic!("button {id:?} not found");
}

fn click<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) {
    let (x, y) = find_point(runtime, id);
    runtime.pointer_down(x, y);
    assert!(runtime.pointer_up(x, y), "click on {id:?} accepted");
    runtime.render().unwrap();
}

/// Same keys/scroll id in both distributions; only their
/// arrangement changes with the size class.
struct PreserveApp;

impl Application for PreserveApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let field = TextField::new(key("field"), ButtonId(901))
            .initial("Hola")
            .build(ctx);
        let check = Checkbox::new(key("check"), ButtonId(902))
            .label("Check")
            .build(ctx);
        let rows = (0..20)
            .map(|i| Text::new(format!("row {i}")).color(theme.colors.on_surface))
            .collect::<Vec<_>>();
        let scroll = SizedBox::new()
            .height(120)
            .child(VerticalScroll::new(ScrollId(88)).child(Column::new().spacing(2).children(rows)))
            .build();
        match ctx.viewport().size_class(&Breakpoints::default()) {
            SizeClass::Compact => Column::new()
                .spacing(8)
                .child(field)
                .child(scroll)
                .child(check)
                .build(),
            _ => Row::new()
                .spacing(8)
                .child(Column::new().spacing(8).child(field).child(check))
                .child(Expanded::new(scroll))
                .build(),
        }
    }
}

#[test]
fn state_and_scroll_survive_distribution_change() {
    let mut runtime = Runtime::new(config(320, 300), PreserveApp).unwrap();

    // Type into the field and toggle the checkbox (compact).
    click(&mut runtime, ButtonId(901));
    runtime
        .dispatch(Event::EditCommand(kairux::editing::EditCommand::MoveEnd))
        .unwrap();
    runtime.dispatch(Event::TextInput("!".to_string())).unwrap();
    click(&mut runtime, ButtonId(902));
    assert_eq!(runtime.widget_state::<bool>(&key("check")), Some(&true));

    // Scroll the history region: probe points until one
    // lands inside the scroll area's clip.
    let mut scrolled = false;
    for y in (50..260).step_by(20) {
        for x in (10..320).step_by(60) {
            if runtime.scroll_vertical(x, y, 120) {
                scrolled = true;
                break;
            }
        }
        if scrolled {
            break;
        }
    }
    assert!(scrolled, "scroll accepted inside the scroll region");
    runtime.render().unwrap();
    let offset_before = runtime.frame().scroll_offset(ScrollId(88));
    assert!(offset_before > 0, "scroll offset applied: {offset_before}");

    // Distribution change: compact column -> expanded row.
    runtime.resize(1000, 300).unwrap();
    runtime.invalidate();
    runtime.flush().unwrap();

    let text = runtime
        .widget_state::<TextFieldState>(&key("field"))
        .expect("field state preserved")
        .controller()
        .text()
        .to_string();
    assert_eq!(text, "Hola!", "draft preserved across resize");
    assert_eq!(
        runtime.widget_state::<bool>(&key("check")),
        Some(&true),
        "toggle preserved across resize"
    );
    assert_eq!(
        runtime.frame().scroll_offset(ScrollId(88)),
        offset_before,
        "scroll offset preserved across resize"
    );
}

fn render(root: &View, width: usize, height: usize) -> Vec<Color> {
    let mut frame = Frame::new(width, height, CLEAR).unwrap();
    frame.render(root).unwrap();
    frame.pixels().to_vec()
}

fn ink_span(
    pixels: &[Color],
    width: usize,
    height: usize,
    ink: Color,
) -> Option<(usize, usize, usize, usize)> {
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            if pixels[y * width + x] == ink {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    found.then_some((min_x, min_y, max_x, max_y))
}

#[test]
fn word_wrap_breaks_words_longer_than_the_line() {
    let long_word = "https://kairux.dev/una/ruta/larguisima/para/probar";
    let text = Text::new(long_word).color(INK).wrap(TextWrap::Word).build();
    let pixels = render(&text, 60, 200);
    let (_, min_y, max_x, max_y) = ink_span(&pixels, 60, 200, INK).expect("visible ink");
    assert!(max_x < 60, "long word stays inside the width: x={max_x}");
    assert!(
        max_y - min_y > 40,
        "long word breaks over several lines: {}px",
        max_y - min_y
    );
}

#[test]
fn long_word_inside_flex_row_stays_inside() {
    // Discord MessageItem shape: fixed avatar + flex column
    // whose content is one long unbroken word.
    let scene = Row::new()
        .spacing(16)
        .child(SizedBox::new().size(40, 40).background(RED))
        .child(
            Expanded::new(
                Text::new("supercalifragilisticoespialidosoextralargo")
                    .color(INK)
                    .wrap(TextWrap::Word),
            )
            .flex(1),
        )
        .build();
    let pixels = render(&scene, 160, 200);
    let (_, min_y, max_x, max_y) = ink_span(&pixels, 160, 200, INK).expect("visible ink");
    assert!(max_x < 160, "no overflow past the row: x={max_x}");
    assert!(
        max_y - min_y > 30,
        "word broken over lines: {}px",
        max_y - min_y
    );
}
