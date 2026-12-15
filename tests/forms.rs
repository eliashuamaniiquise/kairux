//! M07.3 professional forms: multiline editing, sanitization
//! boundary, validation transitions, Select/SearchField/
//! SegmentedControl interaction through the real Runtime
//! dispatch paths (keyboard, pointer, semantics actions).

use kairux::app::{AppConfig, Application};
use kairux::gallery::{GalleryApp, GalleryScreen};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, KeyChord, KeyCode, KeyModifiers, Runtime};
use kairux::widgets::{
    BuildContext, Column, SearchField, SegmentedControl, SegmentedState, Select, SelectState,
    TextField, TextFieldState, ValidationTiming, WidgetKey, min_length_validator,
};
use kairux::{ButtonId, ScrollId, SemanticsAction, View};

fn config() -> AppConfig {
    "width = 480\nheight = 800\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap()
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("forms-test", name)
}

struct FormsApp;

impl Application for FormsApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        ctx.set_theme(theme.clone());
        Column::new()
            .spacing(8)
            .stretch()
            .child(
                TextField::new(key("multi"), ButtonId(1))
                    .initial("ab\ncd")
                    .min_lines(2)
                    .max_lines(4)
                    .semantics_label("Multi")
                    .themed()
                    .build(ctx),
            )
            .child(
                TextField::new(key("single"), ButtonId(2))
                    .initial("abc")
                    .label_text("Name")
                    .semantics_label("Name")
                    .validator(min_length_validator(3, "Use at least 3 characters"))
                    .validation_timing(ValidationTiming::OnBlur)
                    .themed()
                    .build(ctx),
            )
            .child(
                SearchField::new(key("search"), ButtonId(3), ButtonId(4))
                    .initial("hello")
                    .semantics_label("Search")
                    .themed_with(theme)
                    .build(ctx),
            )
            .child(
                Select::new(
                    key("sel"),
                    ButtonId(5),
                    ButtonId(6),
                    ButtonId(9),
                    ScrollId(9),
                )
                .label_text("Choice")
                .semantics_label("Choice")
                .placeholder("Pick")
                .option("alpha".to_string(), "Alpha")
                .option("beta".to_string(), "Beta")
                .themed_with(theme)
                .build(ctx),
            )
            .child(
                SegmentedControl::new(key("seg"), ButtonId(10))
                    .label_text("Period")
                    .option("day", "Day")
                    .option("week", "Week")
                    .option("month", "Month")
                    .initial("day")
                    .themed_with(theme)
                    .build(ctx),
            )
            .build()
    }
}

fn runtime() -> Runtime<FormsApp> {
    Runtime::new(config(), FormsApp).unwrap()
}

fn press(rt: &mut Runtime<FormsApp>, code: KeyCode) {
    rt.dispatch(Event::Key {
        chord: KeyChord::new(code),
    })
    .unwrap();
    rt.flush().unwrap();
    rt.render().unwrap();
}

fn type_text(rt: &mut Runtime<FormsApp>, text: &str) {
    for ch in text.chars() {
        let code = if ch == ' ' {
            KeyCode::Space
        } else {
            KeyCode::Char(ch)
        };
        press(rt, code);
    }
}

fn ctrl_a(rt: &mut Runtime<FormsApp>) {
    rt.dispatch(Event::Key {
        chord: KeyChord {
            code: KeyCode::Char('a'),
            modifiers: KeyModifiers {
                control: true,
                ..KeyModifiers::default()
            },
        },
    })
    .unwrap();
    rt.flush().unwrap();
}

fn text_of(rt: &Runtime<FormsApp>, name: &str) -> String {
    rt.widget_state::<TextFieldState>(&key(name))
        .expect("field state")
        .controller()
        .text()
        .to_string()
}

fn cursor_of(rt: &Runtime<FormsApp>, name: &str) -> usize {
    rt.widget_state::<TextFieldState>(&key(name))
        .expect("field state")
        .controller()
        .cursor()
}

fn node_by_label<A: Application>(rt: &Runtime<A>, label: &str) -> kairux::SemanticsNode {
    rt.semantics_tree()
        .iter()
        .find(|node| node.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing semantics node {label}"))
        .clone()
}

fn node_by_key<A: Application>(rt: &Runtime<A>, name: &str) -> kairux::SemanticsNode {
    rt.semantics_tree()
        .iter()
        .find(|node| node.widget_key.as_ref() == Some(&key(name)))
        .unwrap_or_else(|| panic!("missing semantics node for key {name}"))
        .clone()
}

fn activate<A: Application>(rt: &mut Runtime<A>, label: &str) -> bool {
    // Several nodes can share a label (visible text, the
    // closer inner button node); prefer an activatable one.
    let node = rt
        .semantics_tree()
        .iter()
        .filter(|node| node.label.as_deref() == Some(label))
        .find(|node| node.button_id.is_some())
        .or_else(|| {
            rt.semantics_tree()
                .iter()
                .find(|node| node.label.as_deref() == Some(label))
        })
        .unwrap_or_else(|| panic!("missing semantics node {label}"))
        .clone();
    let id = node.id;
    let result = rt.perform_semantics_action(id, SemanticsAction::Activate);
    rt.flush().unwrap();
    rt.render().unwrap();
    result
}

#[test]
fn multiline_typing_navigation_and_home_end() {
    let mut rt = runtime();
    rt.request_focus(&key("multi")).unwrap();
    rt.flush().unwrap();
    assert_eq!(text_of(&rt, "multi"), "ab\ncd");
    assert_eq!(cursor_of(&rt, "multi"), 5);

    press(&mut rt, KeyCode::ArrowUp);
    assert_eq!(cursor_of(&rt, "multi"), 2, "up keeps the scalar column");
    press(&mut rt, KeyCode::ArrowDown);
    assert_eq!(cursor_of(&rt, "multi"), 5);
    press(&mut rt, KeyCode::Home);
    assert_eq!(
        cursor_of(&rt, "multi"),
        3,
        "home goes to the logical line start"
    );
    press(&mut rt, KeyCode::End);
    assert_eq!(
        cursor_of(&rt, "multi"),
        5,
        "end goes to the logical line end"
    );

    type_text(&mut rt, "X");
    assert_eq!(text_of(&rt, "multi"), "ab\ncdX");
    press(&mut rt, KeyCode::Enter);
    assert_eq!(text_of(&rt, "multi"), "ab\ncdX\n", "enter inserts a break");
    assert_eq!(cursor_of(&rt, "multi"), 7);

    press(&mut rt, KeyCode::Backspace);
    assert_eq!(
        text_of(&rt, "multi"),
        "ab\ncdX",
        "backspace removes the break"
    );

    ctrl_a(&mut rt);
    let state = rt
        .widget_state::<TextFieldState>(&key("multi"))
        .expect("state");
    assert_eq!(state.controller().selection().start(), 0);
    assert_eq!(state.controller().selection().end(), 6);
}

#[test]
fn single_line_sanitizes_text_input_and_ignores_newline_command() {
    let mut rt = runtime();
    rt.request_focus(&key("single")).unwrap();
    rt.flush().unwrap();
    rt.dispatch(Event::TextInput("x\ny\tz\u{85}w".to_string()))
        .unwrap();
    rt.flush().unwrap();
    assert_eq!(text_of(&rt, "single"), "abcx y z w");
    assert!(!text_of(&rt, "single").contains('\n'));

    // Enter in single-line edits nothing but raises the
    // submit-attempt flag.
    press(&mut rt, KeyCode::Enter);
    let state = rt
        .widget_state::<TextFieldState>(&key("single"))
        .expect("state");
    assert!(state.validation_requested());
    assert_eq!(text_of(&rt, "single"), "abcx y z w");
}

#[test]
fn multiline_pointer_places_cursor_on_second_line() {
    let mut rt = runtime();
    let node = node_by_label(&rt, "Multi");
    let (x, y, w, h) = node.bounds;
    // Lower part of the field belongs to the second line.
    let px = (x + 4.0) as usize;
    let py = (y + h - 4.0) as usize;
    assert!(rt.pointer_down(px, py));
    rt.pointer_up(px, py);
    rt.flush().unwrap();
    let cursor = cursor_of(&rt, "multi");
    assert!(
        cursor >= 3,
        "pointer on the second visual line lands after the break (cursor={cursor})"
    );
    let _ = w;
}

#[test]
fn validation_on_blur_shows_then_clears() {
    let mut rt = runtime();
    rt.request_focus(&key("single")).unwrap();
    rt.flush().unwrap();
    // Invalid but untouched: no error description yet.
    ctrl_a(&mut rt);
    press(&mut rt, KeyCode::Backspace);
    rt.flush().unwrap();
    assert_eq!(
        node_by_key(&rt, "single").description,
        None,
        "OnBlur hides the error before blur"
    );
    // Tab moves focus away (touched), the error appears.
    press(&mut rt, KeyCode::Tab);
    assert_eq!(
        node_by_key(&rt, "single").description.as_deref(),
        Some("Use at least 3 characters")
    );
    // Fixing the value clears it live.
    rt.request_focus(&key("single")).unwrap();
    rt.flush().unwrap();
    type_text(&mut rt, "abcd");
    assert_eq!(
        node_by_key(&rt, "single").description,
        None,
        "a valid value clears the stale error"
    );
}

#[test]
fn search_clear_empties_text() {
    let mut rt = runtime();
    assert_eq!(text_of(&rt, "search"), "hello");
    assert!(activate(&mut rt, "Clear search"));
    assert_eq!(text_of(&rt, "search"), "");
    // The clear action disappears with empty text.
    assert!(
        rt.semantics_tree()
            .iter()
            .all(|node| node.label.as_deref() != Some("Clear search"))
    );
}

#[test]
fn select_opens_picks_and_dismisses() {
    let mut rt = runtime();
    let field = node_by_key(&rt, "sel");
    assert_eq!(
        field.value,
        Some(kairux::SemanticsValue::Text("Pick".to_string()))
    );
    assert_eq!(field.expanded, Some(false));

    assert!(activate(&mut rt, "Choice"));
    let state = rt
        .widget_state::<SelectState<String>>(&key("sel"))
        .expect("select state");
    assert!(state.is_open());
    assert_eq!(node_by_key(&rt, "sel").expanded, Some(true));
    assert!(node_by_label(&rt, "Alpha").enabled);
    assert!(node_by_label(&rt, "Beta").enabled);

    // Pick Beta with a real pointer press on its inner
    // button node (the outer semantics node's bounds extend
    // past the painted button, so a bounds-center semantics
    // activation can miss the hit area).
    let beta = rt
        .semantics_tree()
        .iter()
        .find(|node| node.label.as_deref() == Some("Beta") && node.button_id == Some(ButtonId(7)))
        .expect("beta button node")
        .clone();
    let (bx, by, bw, bh) = beta.bounds;
    let (cx, cy) = ((bx + bw / 2.0) as usize, (by + bh / 2.0) as usize);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.flush().unwrap();
    rt.render().unwrap();
    let state = rt
        .widget_state::<SelectState<String>>(&key("sel"))
        .expect("select state");
    assert_eq!(state.selected().map(String::as_str), Some("beta"));
    assert!(!state.is_open());
    assert_eq!(
        node_by_key(&rt, "sel").value,
        Some(kairux::SemanticsValue::Text("Beta".to_string()))
    );

    // Reopen and dismiss with Escape.
    assert!(activate(&mut rt, "Choice"));
    press(&mut rt, KeyCode::Escape);
    let state = rt
        .widget_state::<SelectState<String>>(&key("sel"))
        .expect("select state");
    assert!(!state.is_open(), "escape closes the panel");

    // Reopen and dismiss with the barrier (pointer outside
    // the panel, below it).
    assert!(activate(&mut rt, "Choice"));
    let beta = node_by_label(&rt, "Beta");
    let (bx, by) = (beta.bounds.0 as usize, beta.bounds.1 as usize);
    // Inside the reserved panel area but right of the panel:
    // the barrier owns that region.
    let (px, py) = (bx + 300, by + 10);
    rt.pointer_down(px, py);
    rt.pointer_up(px, py);
    rt.flush().unwrap();
    let state = rt
        .widget_state::<SelectState<String>>(&key("sel"))
        .expect("select state");
    assert!(!state.is_open(), "barrier press dismisses");
    assert_eq!(state.selected().map(String::as_str), Some("beta"));
}

#[test]
fn select_keyboard_open_move_and_confirm() {
    let mut rt = runtime();
    rt.request_focus(&key("sel")).unwrap();
    rt.flush().unwrap();
    press(&mut rt, KeyCode::ArrowDown);
    let state = rt
        .widget_state::<SelectState<String>>(&key("sel"))
        .expect("select state");
    assert!(state.is_open());
    assert_eq!(state.highlighted(), Some(0));
    press(&mut rt, KeyCode::ArrowDown);
    let state = rt
        .widget_state::<SelectState<String>>(&key("sel"))
        .expect("select state");
    assert_eq!(state.highlighted(), Some(1));
    press(&mut rt, KeyCode::Enter);
    let state = rt
        .widget_state::<SelectState<String>>(&key("sel"))
        .expect("select state");
    assert_eq!(state.selected().map(String::as_str), Some("beta"));
    assert!(!state.is_open());
}

#[test]
fn segmented_click_and_arrow_selection() {
    let mut rt = runtime();
    let week = node_by_label(&rt, "Week");
    assert_ne!(week.selected, Some(true));
    assert_eq!(node_by_label(&rt, "Day").selected, Some(true));

    assert!(activate(&mut rt, "Week"));
    let state = rt
        .widget_state::<SegmentedState<&str>>(&key("seg"))
        .expect("segmented state");
    assert_eq!(state.selected().copied(), Some("week"));

    rt.request_focus(&key("seg")).unwrap();
    rt.flush().unwrap();
    press(&mut rt, KeyCode::ArrowRight);
    let state = rt
        .widget_state::<SegmentedState<&str>>(&key("seg"))
        .expect("segmented state");
    assert_eq!(state.selected().copied(), Some("month"));
    press(&mut rt, KeyCode::ArrowRight);
    let state = rt
        .widget_state::<SegmentedState<&str>>(&key("seg"))
        .expect("segmented state");
    assert_eq!(
        state.selected().copied(),
        Some("month"),
        "clamped at the end"
    );
    press(&mut rt, KeyCode::ArrowLeft);
    let state = rt
        .widget_state::<SegmentedState<&str>>(&key("seg"))
        .expect("segmented state");
    assert_eq!(state.selected().copied(), Some("week"));
}

#[test]
fn gallery_forms_screen_renders_and_validates_on_submit() {
    let tall: AppConfig = "width = 480\nheight = 2800\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap();
    let mut rt = Runtime::new(tall, GalleryApp::with_screen(GalleryScreen::Forms)).unwrap();
    assert!(activate(&mut rt, "Submit form"));
    let by_key = |name: &str| {
        rt.semantics_tree()
            .iter()
            .find(|node| node.widget_key.as_ref() == Some(&WidgetKey::new("gallery-forms", name)))
            .cloned()
    };
    let name = by_key("form-name").expect("name field node");
    assert_eq!(name.description.as_deref(), Some("Name is required"));
    let plan = by_key("form-plan").expect("plan select node");
    assert_eq!(plan.description.as_deref(), Some("Choose a plan"));
}

/// Regression (M07.3 device finding): at density 2.75 the
/// multiline measure must wrap at the same logical width
/// the painter uses. Passing a physical width to
/// `LayoutConfig::max_width` (which scales by density
/// internally) made the measure fit the sentence in one
/// wrap line while the painter wrapped it into two more,
/// clipping the third line at the box edge on device.
#[test]
fn multiline_wraps_at_device_density_without_clipping() {
    let mut rt = Runtime::new(config(), GalleryApp::with_screen(GalleryScreen::Forms)).unwrap();
    rt.dispatch(Event::Resize {
        width: 393,
        height: 784,
        density: 2.75,
    })
    .unwrap();
    rt.render().unwrap();
    let node = rt
        .semantics_tree()
        .iter()
        .find(|node| {
            node.widget_key.as_ref() == Some(&WidgetKey::new("gallery-forms", "multiline"))
        })
        .expect("multiline node")
        .clone();
    // Three visual lines (explicit + two wrapped) plus
    // padding: a two-line box (54) was the defect.
    assert!(
        node.bounds.3 >= 70.0,
        "multiline box fits three lines, got height {}",
        node.bounds.3
    );
    let (pw, ph) = rt.frame().pixel_dimensions();
    let (x0, y0, w, h) = node.bounds;
    let scale = 2.75f32;
    let (px0, py0) = ((x0 * scale) as usize, (y0 * scale) as usize);
    let (px1, py1) = (((x0 + w) * scale) as usize, ((y0 + h) * scale) as usize);
    let pixels = rt.pixels();
    let dark_row = |y: usize| -> bool {
        (px0..px1.min(pw)).any(|x| {
            let c = pixels[y * pw + x];
            c.0 < 90 && c.1 < 90 && c.2 < 90
        })
    };
    // Count text bands inside the borders (skipping the
    // border rows themselves): exactly three lines paint.
    let mut bands = 0usize;
    let mut in_band = false;
    for y in (py0 + 4)..(py1.saturating_sub(4)).min(ph) {
        let dark = dark_row(y);
        if dark && !in_band {
            bands += 1;
            in_band = true;
        } else if !dark {
            in_band = false;
        }
    }
    assert_eq!(bands, 3, "three visual lines paint inside the box");
}
