//! Phase 8.2: stable `WidgetKey` identity and persistent runtime-owned state.
//! Three explicitly keyed counters exercise reordering, insertion, removal and
//! property changes using the existing view tree.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, PointerButton, Runtime};
use kairux::widgets::{BuildContext, CounterState, CounterWidget, StatefulWidget, Text, WidgetKey};
use kairux::{Button, ButtonId, Column, Row, StateError, TextStyle, Transition, View};

const WIDTH: usize = 420;
const HEIGHT: usize = 280;
const BTN_REORDER: ButtonId = ButtonId(90);
const BTN_ADD: ButtonId = ButtonId(91);
const BTN_REMOVE: ButtonId = ButtonId(92);
const BTN_LABEL: ButtonId = ButtonId(93);

fn config() -> AppConfig {
    format!("width = {WIDTH}\nheight = {HEIGHT}\ntheme = light\nfont = roboto")
        .parse()
        .unwrap()
}

fn key(scope: &str, name: &str) -> WidgetKey {
    WidgetKey::new(scope, name)
}

/// Locate a real hit point by scanning the scene without assuming layout
/// coordinates.
fn find_point<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) -> (usize, usize) {
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            runtime.pointer_down(x, y);
            if runtime.pressed_button() == Some(id) {
                runtime.pointer_cancel();
                return (x, y);
            }
        }
    }
    panic!("button {id:?} not found in the scene");
}

fn click<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) {
    let (x, y) = find_point(runtime, id);
    runtime.pointer_down(x, y);
    assert_eq!(runtime.pressed_button(), Some(id));
    assert!(runtime.pointer_up(x, y), "completed click on {id:?}");
    runtime.render().unwrap();
}

fn count<A: Application>(runtime: &Runtime<A>, key: &WidgetKey) -> Option<u32> {
    runtime
        .widget_state::<CounterState>(key)
        .map(|state| state.count())
}

// Demo counters and controls.

struct Demo {
    entries: Vec<(WidgetKey, ButtonId)>,
    alt_label: bool,
}

impl Demo {
    fn abc() -> Self {
        Self {
            entries: vec![
                (key("demo", "a"), ButtonId(11)),
                (key("demo", "b"), ButtonId(12)),
                (key("demo", "c"), ButtonId(13)),
            ],
            alt_label: false,
        }
    }
}

impl Application for Demo {
    fn build(&self, _theme: &MaterialTheme) -> View {
        // Context-free preview uses zeroed counters. The runtime calls
        // `build_with_context`.
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(_theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut column = Column::new().spacing(4).child(
            Row::new()
                .spacing(4)
                .child(Button::new("Reorder").id(BTN_REORDER))
                .child(Button::new("Add").id(BTN_ADD))
                .child(Button::new("Remove").id(BTN_REMOVE))
                .child(Button::new("Label").id(BTN_LABEL)),
        );
        for (widget_key, button_id) in &self.entries {
            let label = if self.alt_label && widget_key.name() == "a" {
                "Points"
            } else {
                "Clicks"
            };
            column = column.child(
                CounterWidget::new(widget_key.clone(), *button_id)
                    .label(label)
                    .build(ctx),
            );
        }
        column.build()
    }

    fn on_click(&mut self, id: ButtonId) {
        match id {
            BTN_REORDER => self.entries.reverse(),
            BTN_ADD => {
                if self
                    .entries
                    .iter()
                    .all(|(widget_key, _)| widget_key.name() != "c")
                {
                    self.entries.push((key("demo", "c"), ButtonId(13)));
                }
            }
            BTN_REMOVE => self
                .entries
                .retain(|(widget_key, _)| widget_key.name() != "c"),
            BTN_LABEL => self.alt_label = !self.alt_label,
            _ => {}
        }
    }
}

#[test]
fn key_equality_is_by_scope_and_name_not_memory() {
    use std::collections::HashSet;
    assert_eq!(key("s", "a"), key("s", "a"));
    assert_ne!(key("s", "a"), key("s", "b"));
    assert_ne!(key("left", "n"), key("right", "n"));
    assert_ne!(WidgetKey::root("a"), key("s", "a"));
    let mut set = HashSet::new();
    set.insert(key("s", "a"));
    assert!(
        set.contains(&key("s", "a")),
        "hashed lookup uses real equality"
    );
    assert_eq!(key("s", "a").scope(), "s");
    assert_eq!(key("s", "a").name(), "a");
    assert_eq!(WidgetKey::root("a").scope(), "");
}

#[test]
fn three_counters_are_independent() {
    let mut runtime = Runtime::new(config(), Demo::abc()).unwrap();
    assert_eq!(runtime.local_state_len(), 3);

    click(&mut runtime, ButtonId(11));
    click(&mut runtime, ButtonId(11));
    click(&mut runtime, ButtonId(12));

    assert_eq!(count(&runtime, &key("demo", "a")), Some(2));
    assert_eq!(count(&runtime, &key("demo", "b")), Some(1));
    assert_eq!(count(&runtime, &key("demo", "c")), Some(0));
    assert_eq!(count(&runtime, &key("demo", "otra")), None);
}

#[test]
fn reorder_and_label_change_preserve_state() {
    let mut runtime = Runtime::new(config(), Demo::abc()).unwrap();
    click(&mut runtime, ButtonId(11));
    click(&mut runtime, ButtonId(11));
    click(&mut runtime, ButtonId(13));

    click(&mut runtime, BTN_REORDER);
    click(&mut runtime, BTN_LABEL);

    assert_eq!(count(&runtime, &key("demo", "a")), Some(2));
    assert_eq!(count(&runtime, &key("demo", "b")), Some(0));
    assert_eq!(count(&runtime, &key("demo", "c")), Some(1));
    assert_eq!(runtime.local_state_len(), 3);
}

#[test]
fn removal_frees_state_and_reinsertion_reinitializes() {
    let mut runtime = Runtime::new(config(), Demo::abc()).unwrap();
    click(&mut runtime, ButtonId(13));
    click(&mut runtime, BTN_REMOVE);

    assert_eq!(
        count(&runtime, &key("demo", "c")),
        None,
        "removal releases state"
    );
    assert_eq!(runtime.local_state_len(), 2);

    click(&mut runtime, BTN_ADD);
    assert_eq!(
        count(&runtime, &key("demo", "c")),
        Some(0),
        "reinsertion starts with fresh state"
    );
    assert_eq!(runtime.local_state_len(), 3);
}

#[test]
fn insert_does_not_touch_existing_counters() {
    let entries = vec![
        (key("demo", "a"), ButtonId(11)),
        (key("demo", "b"), ButtonId(12)),
    ];
    let mut runtime = Runtime::new(
        config(),
        Demo {
            entries,
            alt_label: false,
        },
    )
    .unwrap();
    click(&mut runtime, ButtonId(11));

    click(&mut runtime, BTN_ADD);
    assert_eq!(count(&runtime, &key("demo", "a")), Some(1));
    assert_eq!(count(&runtime, &key("demo", "c")), Some(0));
}

#[test]
fn same_name_under_different_scopes_is_independent() {
    let entries = vec![
        (key("left", "n"), ButtonId(11)),
        (key("right", "n"), ButtonId(12)),
    ];
    let mut runtime = Runtime::new(
        config(),
        Demo {
            entries,
            alt_label: false,
        },
    )
    .unwrap();
    click(&mut runtime, ButtonId(11));
    assert_eq!(count(&runtime, &key("left", "n")), Some(1));
    assert_eq!(count(&runtime, &key("right", "n")), Some(0));
}

#[test]
fn pause_preserves_state_and_clicks_do_nothing_suspended() {
    let mut runtime = Runtime::new(config(), Demo::abc()).unwrap();
    click(&mut runtime, ButtonId(11));

    let (x, y) = find_point(&mut runtime, ButtonId(11));
    runtime.pause().unwrap();
    assert!(!runtime.pointer_down(x, y), "suspended: no press");
    assert!(!runtime.pointer_up(x, y));
    runtime.resume().unwrap();

    assert_eq!(count(&runtime, &key("demo", "a")), Some(1));
    click(&mut runtime, ButtonId(11));
    assert_eq!(count(&runtime, &key("demo", "a")), Some(2));
}

#[test]
fn repeated_rebuilds_do_not_grow_the_store() {
    let mut runtime = Runtime::new(config(), Demo::abc()).unwrap();
    for _ in 0..20 {
        runtime.rebuild().unwrap();
    }
    assert_eq!(runtime.local_state_len(), 3);
}

// Build errors.

struct DupeApp {
    dupe: bool,
}

impl Application for DupeApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut column = Column::new().child(Button::new("Duplicate").id(BTN_REORDER));
        column = column.child(CounterWidget::new(key("dupe", "k"), ButtonId(11)).build(ctx));
        if self.dupe {
            column = column.child(CounterWidget::new(key("dupe", "k"), ButtonId(12)).build(ctx));
        }
        column.build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == BTN_REORDER {
            self.dupe = true;
        }
    }
}

#[test]
fn duplicate_key_is_rejected_without_losing_state_or_root() {
    let mut runtime = Runtime::new(config(), DupeApp { dupe: false }).unwrap();
    click(&mut runtime, ButtonId(11));
    click(&mut runtime, ButtonId(11));
    assert_eq!(count(&runtime, &key("dupe", "k")), Some(2));
    let root_before = runtime.root() as *const View;

    click(&mut runtime, BTN_REORDER);
    assert_eq!(
        runtime.take_build_error(),
        Some(StateError::DuplicateKey(key("dupe", "k")))
    );
    assert_eq!(
        count(&runtime, &key("dupe", "k")),
        Some(2),
        "failed builds preserve state"
    );
    assert_eq!(runtime.local_state_len(), 1);
    assert_eq!(
        runtime.root() as *const View,
        root_before,
        "previous root survives"
    );
    assert!(
        runtime.rebuild().is_err(),
        "duplicate claim still rejects rebuild"
    );
}

struct TypeApp {
    as_counter: bool,
}

impl Application for TypeApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        if self.as_counter {
            let _ = ctx.state::<CounterState>(&key("t", "x"), CounterState::new);
        } else {
            let _ = ctx.state::<String>(&key("t", "x"), || "hello".to_string());
        }
        Column::new()
            .child(Button::new("Change type").id(BTN_REORDER))
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == BTN_REORDER {
            self.as_counter = true;
        }
    }
}

#[test]
fn type_mismatch_is_rejected_and_previous_state_survives() {
    let mut runtime = Runtime::new(config(), TypeApp { as_counter: false }).unwrap();
    assert_eq!(
        runtime
            .widget_state::<String>(&key("t", "x"))
            .map(String::as_str),
        Some("hello")
    );
    click(&mut runtime, BTN_REORDER);
    match runtime.take_build_error() {
        Some(StateError::TypeMismatch { key: k, .. }) => assert_eq!(k, key("t", "x")),
        other => panic!("expected TypeMismatch, got {other:?}"),
    }
    assert_eq!(
        runtime
            .widget_state::<String>(&key("t", "x"))
            .map(String::as_str),
        Some("hello"),
        "previous state remains available under its original type"
    );
    assert_eq!(count(&runtime, &key("t", "x")), None);
}

struct BadBindApp;

impl Application for BadBindApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        Column::new()
            .child(Button::new("X").id(ButtonId(11)))
            .build()
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        ctx.bind_button(
            ButtonId(11),
            key("bad", "k"),
            |_state: &mut CounterState| true,
        );
        Column::new()
            .child(Button::new("X").id(ButtonId(11)))
            .build()
    }
}

#[test]
fn binding_without_claimed_state_is_rejected_at_startup() {
    let error = Runtime::new(config(), BadBindApp).err().unwrap();
    assert!(
        error.to_string().contains("without matching state claimed"),
        "error: {error}"
    );
}

struct DuplicateBindingApp;

impl Application for DuplicateBindingApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut column = Column::new();
        column = column.child(CounterWidget::new(key("dup", "a"), ButtonId(11)).build(ctx));
        column = column.child(CounterWidget::new(key("dup", "b"), ButtonId(11)).build(ctx));
        column.build()
    }
}

#[test]
fn two_widgets_binding_the_same_button_is_rejected_at_startup() {
    let error = Runtime::new(config(), DuplicateBindingApp).err().unwrap();
    assert!(
        error.to_string().contains("registered by two components"),
        "error: {error}"
    );
}

// No-op handler, drop and compatibility.

struct OnceState(u8);
struct OnceWidget {
    widget_key: WidgetKey,
    button_id: ButtonId,
}

impl StatefulWidget for OnceWidget {
    type State = OnceState;

    fn key(&self) -> &WidgetKey {
        &self.widget_key
    }

    fn initial_state(&self) -> OnceState {
        OnceState(0)
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        let value = ctx.state::<OnceState>(&self.widget_key, || OnceState(0)).0;
        let widget_key = self.widget_key.clone();
        ctx.bind_button(self.button_id, widget_key, |state: &mut OnceState| {
            if state.0 < 1 {
                state.0 += 1;
                true
            } else {
                false
            }
        });
        Column::new()
            .child(Text::new(format!("Times: {value}")))
            .child(Button::new("Once").id(self.button_id))
            .build()
    }
}

struct OnceApp;

impl Application for OnceApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        OnceWidget {
            widget_key: key("once", "o"),
            button_id: ButtonId(11),
        }
        .build(ctx)
    }
}

#[test]
fn handler_without_change_does_not_rebuild() {
    let mut runtime = Runtime::new(config(), OnceApp).unwrap();
    let (x, y) = find_point(&mut runtime, ButtonId(11));

    let down = runtime
        .dispatch(Event::PointerDown {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x,
            y,
        })
        .unwrap();
    assert!(down.render_needed);
    let up = runtime
        .dispatch(Event::PointerUp {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x,
            y,
        })
        .unwrap();
    assert!(up.rebuilt, "first click changes state");
    runtime.render().unwrap();

    let (x, y) = find_point(&mut runtime, ButtonId(11));
    runtime
        .dispatch(Event::PointerDown {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x,
            y,
        })
        .unwrap();
    let up = runtime
        .dispatch(Event::PointerUp {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x,
            y,
        })
        .unwrap();
    assert!(!up.rebuilt, "second click: no change or rebuild");
    assert_eq!(
        runtime.pending_invalidation(),
        kairux::runtime::Invalidation::None
    );
}

struct DropState {
    dropped: Rc<Cell<bool>>,
}

impl Drop for DropState {
    fn drop(&mut self) {
        self.dropped.set(true);
    }
}

struct DropApp {
    dropped: Rc<Cell<bool>>,
}

impl Application for DropApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        Column::new()
            .child(Button::new("X").id(ButtonId(11)))
            .build()
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let dropped = self.dropped.clone();
        let _ = ctx.state::<DropState>(&key("drop", "d"), || DropState { dropped });
        Column::new()
            .child(Button::new("X").id(ButtonId(11)))
            .build()
    }
}

#[test]
fn destroying_runtime_drops_local_state() {
    let dropped = Rc::new(Cell::new(false));
    {
        let runtime = Runtime::new(
            config(),
            DropApp {
                dropped: dropped.clone(),
            },
        )
        .unwrap();
        assert_eq!(runtime.local_state_len(), 1);
        assert!(!dropped.get());
    }
    assert!(dropped.get(), "dropping the runtime drops its state");
}

#[test]
fn stateless_application_keeps_working_via_default_build_with_context() {
    struct Plain {
        clicks: u32,
        transition: Transition,
    }
    impl Application for Plain {
        fn build(&self, theme: &MaterialTheme) -> View {
            Column::new()
                .child(Text::new(format!("Clicks: {}", self.clicks)))
                .child(
                    Button::new("Increment")
                        .id(BTN_REORDER)
                        .child(theme.styled_text(
                            "Increment",
                            theme.typography.label,
                            theme.colors.on_primary_container,
                        )),
                )
                .build()
        }

        fn on_click(&mut self, id: ButtonId) {
            if id == BTN_REORDER {
                self.clicks += 1;
                self.transition.retarget(u16::MAX, 1000);
            }
        }
    }
    let _ = TextStyle::default();
    let mut runtime = Runtime::new(
        config(),
        Plain {
            clicks: 0,
            transition: Transition::new(0),
        },
    )
    .unwrap();
    click(&mut runtime, BTN_REORDER);
    assert_eq!(runtime.application().clicks, 1);
    // Stateless components retain no local state.
    assert_eq!(runtime.local_state_len(), 0);
    let _ = Duration::from_millis(1);
}

// Phase 8.3: failed build consistency regressions.

/// Initially build a counter, then claim a new key before failing with a
/// duplicate existing key.
struct FailAfterInsertApp {
    fail: bool,
}

impl Application for FailAfterInsertApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut column = Column::new().child(Button::new("Fallar").id(BTN_REORDER));
        column = column.child(CounterWidget::new(key("f", "old"), ButtonId(11)).build(ctx));
        if self.fail {
            // Insert a new key before the error.
            let _ = ctx.state::<CounterState>(&key("f", "new"), CounterState::new);
            // Duplicate the existing key to invalidate the build.
            let _ = ctx.state::<CounterState>(&key("f", "old"), CounterState::new);
        }
        column.build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == BTN_REORDER {
            self.fail = true;
        }
    }
}

#[test]
fn failed_build_does_not_retain_new_keys() {
    let mut runtime = Runtime::new(config(), FailAfterInsertApp { fail: false }).unwrap();
    assert_eq!(runtime.local_state_len(), 1);
    click(&mut runtime, ButtonId(11));

    click(&mut runtime, BTN_REORDER);
    assert!(matches!(
        runtime.take_build_error(),
        Some(StateError::DuplicateKey(_))
    ));
    assert_eq!(
        runtime.local_state_len(),
        1,
        "failed builds discard new keys"
    );
    assert_eq!(count(&runtime, &key("f", "new")), None);
    assert_eq!(
        count(&runtime, &key("f", "old")),
        Some(1),
        "pre-existing state survives"
    );

    // Another failed attempt retains no new state.
    assert!(runtime.rebuild().is_err());
    assert_eq!(runtime.local_state_len(), 1);
}

struct DropFlagState {
    dropped: Rc<Cell<bool>>,
}

impl Drop for DropFlagState {
    fn drop(&mut self) {
        self.dropped.set(true);
    }
}

struct FailWithDropApp {
    dropped: Rc<Cell<bool>>,
}

impl Application for FailWithDropApp {
    fn build(&self, _theme: &MaterialTheme) -> View {
        Column::new()
            .child(Button::new("X").id(ButtonId(11)))
            .build()
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let dropped = self.dropped.clone();
        let _ = ctx.state::<DropFlagState>(&key("fd", "tmp"), || DropFlagState { dropped });
        let _ = ctx.state::<DropFlagState>(&key("fd", "tmp"), || DropFlagState {
            dropped: Rc::new(Cell::new(false)),
        });
        Column::new()
            .child(Button::new("X").id(ButtonId(11)))
            .build()
    }
}

#[test]
fn failed_build_drops_staged_state_immediately() {
    let dropped = Rc::new(Cell::new(false));
    let result = Runtime::new(
        config(),
        FailWithDropApp {
            dropped: dropped.clone(),
        },
    );
    assert!(result.is_err(), "duplicate initial claims must fail");
    assert!(dropped.get(), "failed builds immediately drop staged state");
}

#[test]
fn handler_mutation_survives_failed_rebuild_documented() {
    // Mutations by handlers to existing `Any` values survive failed rebuilds; the
    // applied root remains intact.
    let mut runtime = Runtime::new(config(), DupeApp { dupe: false }).unwrap();
    click(&mut runtime, ButtonId(11));
    let root_before = runtime.root() as *const View;
    assert_eq!(count(&runtime, &key("dupe", "k")), Some(1));

    click(&mut runtime, BTN_REORDER);
    assert!(matches!(
        runtime.take_build_error(),
        Some(StateError::DuplicateKey(_))
    ));
    assert_eq!(runtime.root() as *const View, root_before);
    // The previous click mutation survives.
    assert_eq!(count(&runtime, &key("dupe", "k")), Some(1));
}

#[test]
fn binding_takes_precedence_over_manual_on_click_with_same_id() {
    struct BothApp {
        manual_clicks: u32,
    }
    impl Application for BothApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut store = kairux::widgets::StateStore::default();
            let mut ctx = BuildContext::new(&mut store);
            self.build_with_context(theme, &mut ctx)
        }

        fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
            Column::new()
                .child(CounterWidget::new(key("both", "c"), ButtonId(11)).build(ctx))
                .build()
        }

        fn on_click(&mut self, id: ButtonId) {
            if id == ButtonId(11) {
                self.manual_clicks += 1;
            }
        }
    }
    let mut runtime = Runtime::new(config(), BothApp { manual_clicks: 0 }).unwrap();
    click(&mut runtime, ButtonId(11));
    assert_eq!(count(&runtime, &key("both", "c")), Some(1));
    assert_eq!(
        runtime.application().manual_clicks,
        0,
        "registered bindings take precedence over application clicks"
    );
}
