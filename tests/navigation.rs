//! Phase 07D: typed navigation (push/pop/replace/pop_to,
//! results, state preservation) and overlays (stack order,
//! modal barrier blocking, focus trap + restore, Back
//! priority, viewport/keyboard-aware placement, binding
//! cleanup on close).

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, Runtime};
use kairux::widgets::{
    Breakpoints, BuildContext, Button, Checkbox, Column, Navigator, OverlayEntry, OverlayId,
    OverlayKind, OverlayStack, OverlayView, SizeClass, Text, TextField, ViewportInfo, WidgetKey,
    WindowInsets, overlay_host,
};
use kairux::{ButtonId, Color, Frame, SizedBox, View};

const RED: Color = Color(220, 40, 40);
const GREEN: Color = Color(40, 190, 60);
const BLUE: Color = Color(40, 80, 220);
const BARRIER_ID: ButtonId = ButtonId(910);

fn config(width: usize, height: usize) -> AppConfig {
    format!("width = {width}\nheight = {height}\ntheme = light\nfont = roboto")
        .parse()
        .unwrap()
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("test-nav", name)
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

// --- Navigator (pure) ---------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Screen {
    Home,
    Detail(String),
    Settings,
}

#[test]
fn navigator_push_pop_replace_popto_and_results() {
    let mut nav: Navigator<Screen, String> = Navigator::new(Screen::Home);
    assert_eq!(nav.current(), &Screen::Home);
    assert!(!nav.can_pop());
    assert_eq!(nav.pop(), None, "root is never popped");

    nav.push(Screen::Detail("a".to_string()));
    nav.push(Screen::Detail("b".to_string()));
    assert_eq!(nav.len(), 3);
    assert_eq!(nav.current(), &Screen::Detail("b".to_string()));

    // pop_to a missing screen changes nothing.
    assert!(!nav.pop_to(&Screen::Settings));
    assert_eq!(nav.len(), 3);

    // pop with a typed result.
    let popped = nav.pop_with_result("done-b".to_string());
    assert_eq!(popped, Some(Screen::Detail("b".to_string())));
    assert_eq!(nav.take_result(), Some("done-b".to_string()));
    assert_eq!(nav.take_result(), None, "result delivered exactly once");

    // replace keeps depth.
    nav.replace(Screen::Settings);
    assert_eq!(nav.current(), &Screen::Settings);
    assert_eq!(nav.len(), 2);

    // pop_to an existing screen and to the root.
    nav.push(Screen::Detail("c".to_string()));
    assert!(nav.pop_to(&Screen::Home));
    assert_eq!(nav.history(), &[Screen::Home]);
    nav.push(Screen::Detail("x".to_string()));
    assert_eq!(nav.pop_to_root(), 1);
    assert_eq!(nav.current(), &Screen::Home);

    // Independent navigators never share history.
    let mut other: Navigator<Screen> = Navigator::new(Screen::Settings);
    other.push(Screen::Home);
    assert_eq!(nav.len(), 1);
    assert_eq!(other.len(), 2);
}

// --- Navigator through the Runtime (state preservation) -----------------

struct NavApp {
    nav: Navigator<Screen, String>,
}

impl Application for NavApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let label = match self.nav.current() {
            Screen::Home => "Home".to_string(),
            Screen::Detail(name) => format!("Detail {name}"),
            Screen::Settings => "Settings".to_string(),
        };
        Column::new()
            .spacing(8)
            .child(Text::new(label).color(theme.colors.on_surface))
            .child(Button::new("Push A").id(ButtonId(10)))
            .child(Button::new("Push B").id(ButtonId(11)))
            .child(Button::new("Pop result").id(ButtonId(12)))
            .child(Button::new("Pop").id(ButtonId(13)))
            .child(Button::new("To root").id(ButtonId(14)))
            .child(
                Checkbox::new(key("check"), ButtonId(20))
                    .label("Persist")
                    .build(ctx),
            )
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        match id {
            ButtonId(10) => self.nav.push(Screen::Detail("a".to_string())),
            ButtonId(11) => self.nav.push(Screen::Detail("b".to_string())),
            ButtonId(12) => {
                let _ = self.nav.pop_with_result("result-b".to_string());
            }
            ButtonId(13) => {
                let _ = self.nav.pop();
            }
            ButtonId(14) => {
                self.nav.pop_to_root();
            }
            _ => {}
        }
    }
}

#[test]
fn navigator_through_runtime_preserves_state_and_results() {
    let app = NavApp {
        nav: Navigator::new(Screen::Home),
    };
    let mut runtime = Runtime::new(config(320, 300), app).unwrap();

    click(&mut runtime, ButtonId(20));
    assert_eq!(runtime.widget_state::<bool>(&key("check")), Some(&true));

    click(&mut runtime, ButtonId(10));
    click(&mut runtime, ButtonId(11));
    assert_eq!(
        runtime.application().nav.current(),
        &Screen::Detail("b".to_string())
    );
    // State built under pushed screens still resolves.
    assert_eq!(runtime.widget_state::<bool>(&key("check")), Some(&true));

    click(&mut runtime, ButtonId(12));
    assert_eq!(
        runtime.application().nav.current(),
        &Screen::Detail("a".to_string())
    );
    assert_eq!(
        runtime.application().nav.take_result(),
        Some("result-b".to_string())
    );

    click(&mut runtime, ButtonId(14));
    assert_eq!(runtime.application().nav.current(), &Screen::Home);
    assert_eq!(runtime.widget_state::<bool>(&key("check")), Some(&true));
}

// --- Overlays through the Runtime ----------------------------------------

#[derive(Clone)]
enum Payload {
    EditDialog,
}

struct OverlayApp {
    overlays: OverlayStack<Payload>,
    base_clicks: u32,
    save_clicks: u32,
}

impl OverlayApp {
    fn new() -> Self {
        Self {
            overlays: OverlayStack::new(),
            base_clicks: 0,
            save_clicks: 0,
        }
    }

    fn dialog_open(&self) -> bool {
        self.overlays
            .top()
            .is_some_and(|entry| matches!(entry.data, Payload::EditDialog))
    }
}

impl Application for OverlayApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let base = Column::new()
            .spacing(8)
            .child(Button::new("Base").id(ButtonId(20)))
            .child(
                TextField::new(key("base-field"), ButtonId(21))
                    .initial("base")
                    .build(ctx),
            )
            .child(Button::new("Open dialog").id(ButtonId(22)))
            .build();
        let viewport = ctx.viewport();
        let mut views = Vec::new();
        if self.dialog_open() {
            let content = ctx.with_overlay_scope(|ctx| {
                Column::new()
                    .spacing(8)
                    .child(Text::new("Edit dialog").color(theme.colors.on_surface))
                    .child(
                        TextField::new(key("dialog-field"), ButtonId(23))
                            .initial("edit")
                            .build(ctx),
                    )
                    .child(Button::new("Save").id(ButtonId(24)))
                    .child(Button::new("Cancel").id(ButtonId(25)))
                    .build()
            });
            views.push(OverlayView::new(OverlayKind::Dialog, content).modal(true));
        }
        overlay_host(base, &viewport, views, BARRIER_ID)
    }

    fn on_back(&mut self) -> bool {
        self.overlays.pop().is_some()
    }

    fn on_click(&mut self, id: ButtonId) {
        match id {
            ButtonId(20) => self.base_clicks += 1,
            ButtonId(22) => {
                self.overlays.push(OverlayEntry::new(
                    OverlayId(1),
                    OverlayKind::Dialog,
                    Payload::EditDialog,
                ));
            }
            ButtonId(24) => {
                self.save_clicks += 1;
                let _ = self.overlays.pop();
            }
            ButtonId(25) => {
                let _ = self.overlays.pop();
            }
            BARRIER_ID
                if self
                    .overlays
                    .top()
                    .is_some_and(|entry| entry.dismiss_on_barrier)
                => {
                    let _ = self.overlays.pop();
                }
            _ => {}
        }
    }
}

#[test]
fn modal_barrier_blocks_base_and_dismisses_on_outside_tap() {
    let mut runtime = Runtime::new(config(320, 300), OverlayApp::new()).unwrap();
    let base_point = find_point(&mut runtime, ButtonId(20));

    click(&mut runtime, ButtonId(22));
    assert!(runtime.application().dialog_open());

    // Pressing where the base button sits now hits the barrier.
    runtime.pointer_down(base_point.0, base_point.1);
    assert_eq!(runtime.pressed_button(), Some(BARRIER_ID));
    runtime.pointer_up(base_point.0, base_point.1);
    runtime.render().unwrap();
    assert_eq!(
        runtime.application().base_clicks,
        0,
        "base never received the click"
    );
    assert!(
        !runtime.application().dialog_open(),
        "barrier tap dismissed"
    );

    // Reopen and tap a corner outside the panel: also barrier.
    click(&mut runtime, ButtonId(22));
    runtime.pointer_down(4, 4);
    runtime.pointer_up(4, 4);
    runtime.render().unwrap();
    assert!(!runtime.application().dialog_open());
}

#[test]
fn overlay_bindings_die_on_close() {
    let mut runtime = Runtime::new(config(320, 300), OverlayApp::new()).unwrap();
    click(&mut runtime, ButtonId(22));
    let save_point = find_point(&mut runtime, ButtonId(24));
    click(&mut runtime, ButtonId(25));
    assert!(!runtime.application().dialog_open());

    // The old Save location no longer reaches the handler.
    runtime.pointer_down(save_point.0, save_point.1);
    let pressed = runtime.pressed_button();
    runtime.pointer_up(save_point.0, save_point.1);
    runtime.render().unwrap();
    assert_ne!(pressed, Some(ButtonId(24)));
    assert_eq!(runtime.application().save_clicks, 0);
}

#[test]
fn focus_traps_inside_modal_and_restores_on_close() {
    let mut runtime = Runtime::new(config(320, 300), OverlayApp::new()).unwrap();
    click(&mut runtime, ButtonId(21));
    assert_eq!(runtime.focused_widget(), Some(&key("base-field")));

    click(&mut runtime, ButtonId(22));
    assert!(runtime.application().dialog_open());

    // Cycling cannot leave the dialog scope.
    runtime.dispatch(Event::FocusNext).unwrap();
    assert_eq!(runtime.focused_widget(), Some(&key("dialog-field")));
    runtime.dispatch(Event::FocusNext).unwrap();
    assert_eq!(
        runtime.focused_widget(),
        Some(&key("dialog-field")),
        "no wrap back to the base field"
    );
    // Programmatic requests outside the trap are refused.
    runtime
        .dispatch(Event::FocusRequested {
            key: key("base-field"),
        })
        .unwrap();
    assert_eq!(runtime.focused_widget(), Some(&key("dialog-field")));

    // Closing restores the pre-overlay focus.
    click(&mut runtime, ButtonId(25));
    assert_eq!(runtime.focused_widget(), Some(&key("base-field")));
}

#[test]
fn back_closes_ime_before_overlays() {
    let mut runtime = Runtime::new(config(320, 300), OverlayApp::new()).unwrap();
    click(&mut runtime, ButtonId(22));
    click(&mut runtime, ButtonId(23));
    assert_eq!(runtime.focused_widget(), Some(&key("dialog-field")));

    // Keyboard open: first Back only clears focus (IME side).
    runtime.set_keyboard_occlusion(180.0);
    let outcome = runtime.dispatch(Event::BackRequested).unwrap();
    assert!(outcome.render_needed);
    assert_eq!(runtime.focused_widget(), None);
    assert!(
        runtime.application().dialog_open(),
        "overlay survives the IME-close Back"
    );

    // Second Back reaches the overlay.
    runtime.dispatch(Event::BackRequested).unwrap();
    assert!(!runtime.application().dialog_open());
}

struct OnBackApp {
    depth: usize,
}

impl Application for OnBackApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        Column::new()
            .child(Text::new(format!("depth {}", self.depth)).color(theme.colors.on_surface))
            .child(Button::new("Push").id(ButtonId(30)))
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == ButtonId(30) {
            self.depth += 1;
        }
    }

    fn on_back(&mut self) -> bool {
        if self.depth > 0 {
            self.depth -= 1;
            true
        } else {
            false
        }
    }
}

#[test]
fn application_on_back_is_the_fallback_after_bindings() {
    let mut runtime = Runtime::new(config(320, 200), OnBackApp { depth: 0 }).unwrap();
    click(&mut runtime, ButtonId(30));
    click(&mut runtime, ButtonId(30));
    assert_eq!(runtime.application().depth, 2);

    let outcome = runtime.dispatch(Event::BackRequested).unwrap();
    assert!(outcome.rebuilt);
    assert_eq!(runtime.application().depth, 1);

    runtime.dispatch(Event::BackRequested).unwrap();
    assert_eq!(runtime.application().depth, 0);

    // Nothing left to consume: default outcome.
    let outcome = runtime.dispatch(Event::BackRequested).unwrap();
    assert_eq!(outcome, kairux::runtime::EventOutcome::default());
}

// --- Placement (render-level) ---------------------------------------------

fn render_view(view: &View, width: usize, height: usize) -> Vec<Color> {
    let mut frame = Frame::new(width, height, Color(250, 250, 250)).unwrap();
    frame.render(view).unwrap();
    frame.pixels().to_vec()
}

fn span_of(
    pixels: &[Color],
    width: usize,
    height: usize,
    color: Color,
) -> (usize, usize, usize, usize) {
    let mut found = (usize::MAX, usize::MAX, 0usize, 0usize);
    for y in 0..height {
        for x in 0..width {
            if pixels[y * width + x] == color {
                found.0 = found.0.min(x);
                found.1 = found.1.min(y);
                found.2 = found.2.max(x);
                found.3 = found.3.max(y);
            }
        }
    }
    found
}

#[test]
fn overlay_order_paints_later_entries_on_top() {
    let viewport = ViewportInfo::new(300.0, 200.0, 1.0);
    let base = SizedBox::new().size(300, 200).background(BLUE).build();
    let red = SizedBox::new().size(160, 120).background(RED).build();
    let green = SizedBox::new().size(80, 60).background(GREEN).build();
    let host = overlay_host(
        base,
        &viewport,
        vec![
            OverlayView::new(OverlayKind::Dialog, red).modal(false),
            OverlayView::new(OverlayKind::Dialog, green).modal(false),
        ],
        BARRIER_ID,
    );
    let pixels = render_view(&host, 300, 200);
    let (gx0, gy0, gx1, gy1) = span_of(&pixels, 300, 200, GREEN);
    assert!(gx1 > gx0 && gy1 > gy0, "top entry painted");
    // Center of the viewport is inside the green (top) panel.
    assert_eq!(pixels[100 * 300 + 150], GREEN);
    assert_eq!(pixels[10 * 300 + 10], BLUE, "base visible at corners");
}

#[test]
fn dialog_is_clamped_inside_the_viewport() {
    let viewport = ViewportInfo::new(200.0, 120.0, 1.0);
    let base = SizedBox::new().size(200, 120).background(BLUE).build();
    let huge = SizedBox::new().size(400, 400).background(RED).build();
    let host = overlay_host(
        base,
        &viewport,
        vec![OverlayView::new(OverlayKind::Dialog, huge)],
        BARRIER_ID,
    );
    let pixels = render_view(&host, 200, 120);
    assert!(
        !pixels.contains(&Color(90, 224, 190)),
        "the modal barrier scrim must not leak the mint default"
    );
    let (x0, y0, x1, y1) = span_of(&pixels, 200, 120, RED);
    assert!(
        x1 < 200 && y1 < 120,
        "panel stays inside: {x0},{y0}-{x1},{y1}"
    );
    assert!(x0 <= 16 && y0 <= 16, "panel margin respected: {x0},{y0}");
}

#[test]
fn bottom_sheet_sits_above_keyboard_occlusion() {
    // Overlay keyboard of 80px in a 300px window: the sheet
    // bottom must end at the visible height (220), not 300.
    let viewport = ViewportInfo::from_frame(300.0, 300.0, 1.0, WindowInsets::ZERO, true, 80.0);
    let base = SizedBox::new().size(300, 300).background(BLUE).build();
    let sheet = SizedBox::new().size(200, 40).background(RED).build();
    let host = overlay_host(
        base,
        &viewport,
        vec![OverlayView::new(OverlayKind::BottomSheet, sheet).modal(false)],
        BARRIER_ID,
    );
    let pixels = render_view(&host, 300, 300);
    let (_, _, _, y1) = span_of(&pixels, 300, 300, RED);
    assert_eq!(y1, 219, "sheet ends at the visible bottom (220)");
}

#[test]
fn anchored_popup_clamps_inside_viewport() {
    let viewport = ViewportInfo::new(300.0, 200.0, 1.0);
    let base = SizedBox::new().size(300, 200).background(BLUE).build();
    let popup = SizedBox::new().size(120, 60).background(RED).build();
    let host = overlay_host(
        base,
        &viewport,
        vec![
            OverlayView::new(OverlayKind::PopupMenu, popup)
                .modal(false)
                .anchor(280.0, 180.0, 16.0, 16.0),
        ],
        BARRIER_ID,
    );
    let pixels = render_view(&host, 300, 200);
    let (x0, y0, x1, y1) = span_of(&pixels, 300, 200, RED);
    assert!(
        x1 < 300 && y1 < 200,
        "anchored popup inside: {x0},{y0}-{x1},{y1}"
    );
    assert!(x0 < 280, "popup shifted left to fit: x0={x0}");
}

#[test]
fn breakpoints_gate_the_host_size_class() {
    // Same overlay, different size classes via 07C breakpoints.
    let bp = Breakpoints::default();
    assert_eq!(
        ViewportInfo::new(500.0, 800.0, 1.0).size_class(&bp),
        SizeClass::Compact
    );
    assert_eq!(
        ViewportInfo::new(700.0, 800.0, 1.0).size_class(&bp),
        SizeClass::Medium
    );
    assert_eq!(
        ViewportInfo::new(900.0, 800.0, 1.0).size_class(&bp),
        SizeClass::Expanded
    );
}

#[test]
fn navigator_transition_token_maps_direction_and_sequence() {
    use kairux::widgets::SwitchTransition;

    let mut nav: Navigator<Screen> = Navigator::new(Screen::Home);
    assert_eq!(nav.transition_token(), (0, SwitchTransition::None));

    nav.push(Screen::Detail("a".to_string()));
    let first = nav.transition_token();
    assert_eq!(first.1, SwitchTransition::Slide, "Push derives Slide");
    assert!(first.0 >= 1, "token advanced on push");
    // Peek semantics: stable until the next operation.
    assert_eq!(nav.transition_token(), first);

    nav.push(Screen::Settings);
    let second = nav.transition_token();
    assert!(second.0 > first.0, "each operation bumps the token");

    nav.pop();
    let popped = nav.transition_token();
    assert_eq!(popped.1, SwitchTransition::SlideBack, "Pop derives SlideBack");
    assert!(popped.0 > second.0);

    nav.replace(Screen::Home);
    let replaced = nav.transition_token();
    assert_eq!(replaced.1, SwitchTransition::Fade, "Replace derives Fade");

    // pop_to records a Pop (back direction).
    nav.push(Screen::Detail("b".to_string()));
    assert!(nav.pop_to(&Screen::Home));
    assert_eq!(nav.transition_token().1, SwitchTransition::SlideBack);

    // Clones carry the sequence (state snapshots stay coherent).
    let cloned = nav.clone();
    assert_eq!(cloned.transition_token(), nav.transition_token());
}

// --- Back precedence with the navigator helper (M08.1) ---------------------

#[derive(Clone, Copy, PartialEq)]
enum BackScreen {
    Home,
    Detail,
}

struct BackState {
    nav: Navigator<BackScreen>,
    overlay_open: bool,
}

struct BackApp {
    on_back_called: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Application for BackApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let viewport = ctx.viewport();
        let key = key("back-nav");
        let (screen, overlay_open) = {
            let state = ctx.state::<BackState>(&key, || BackState {
                nav: Navigator::new(BackScreen::Home),
                overlay_open: false,
            });
            (*state.nav.current(), state.overlay_open)
        };
        ctx.bind_button(ButtonId(10), key.clone(), |s: &mut BackState| {
            s.nav.push(BackScreen::Detail);
            true
        });
        ctx.bind_button(ButtonId(11), key.clone(), |s: &mut BackState| {
            s.overlay_open = true;
            true
        });
        // Canonical order: navigator registered first,
        // overlay closer second (wins reverse dispatch).
        kairux::widgets::bind_navigator_back(ctx, key.clone(), |s: &mut BackState| &mut s.nav);
        ctx.bind_back(key.clone(), |s: &mut BackState| {
            if s.overlay_open {
                s.overlay_open = false;
                true
            } else {
                false
            }
        });
        ctx.bind_button(BARRIER_ID, key.clone(), |s: &mut BackState| {
            if s.overlay_open {
                s.overlay_open = false;
                true
            } else {
                false
            }
        });

        let label = match screen {
            BackScreen::Home => "Home",
            BackScreen::Detail => "Detail",
        };
        let base = Column::new()
            .spacing(8)
            .child(Text::new(label).color(theme.colors.on_surface))
            .child(Button::new("Push").id(ButtonId(10)))
            .child(Button::new("Open").id(ButtonId(11)))
            .build();
        let views = if overlay_open {
            vec![OverlayView::new(
                OverlayKind::Dialog,
                Text::new("OverlayPanel").color(theme.colors.on_surface).build(),
            )]
        } else {
            Vec::new()
        };
        overlay_host(base, &viewport, views, BARRIER_ID)
    }

    fn on_back(&mut self) -> bool {
        self.on_back_called
            .store(true, std::sync::atomic::Ordering::SeqCst);
        true
    }
}

fn has_semantics_label<A: Application>(runtime: &Runtime<A>, label: &str) -> bool {
    runtime
        .semantics_tree()
        .iter()
        .any(|node| node.label.as_deref() == Some(label))
}

#[test]
fn back_precedence_overlay_then_navigator_then_on_back() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let called = Arc::new(AtomicBool::new(false));
    let mut runtime = Runtime::new(
        config(320, 300),
        BackApp {
            on_back_called: called.clone(),
        },
    )
    .unwrap();

    click(&mut runtime, ButtonId(10)); // Push Detail
    assert!(has_semantics_label(&runtime, "Detail"));
    click(&mut runtime, ButtonId(11)); // Open overlay
    assert!(has_semantics_label(&runtime, "OverlayPanel"));

    // Back 1: overlay closes; navigator and on_back untouched.
    runtime.dispatch(Event::BackRequested).unwrap();
    runtime.render().unwrap();
    assert!(!has_semantics_label(&runtime, "OverlayPanel"), "overlay consumed Back");
    assert!(has_semantics_label(&runtime, "Detail"), "navigator not popped yet");
    assert!(!called.load(Ordering::SeqCst));

    // Back 2: navigator pops to Home.
    runtime.dispatch(Event::BackRequested).unwrap();
    runtime.render().unwrap();
    assert!(has_semantics_label(&runtime, "Home"), "navigator consumed Back");
    assert!(!called.load(Ordering::SeqCst));

    // Back 3: only Application::on_back remains.
    runtime.dispatch(Event::BackRequested).unwrap();
    runtime.render().unwrap();
    assert!(called.load(Ordering::SeqCst), "on_back reached last");
}
