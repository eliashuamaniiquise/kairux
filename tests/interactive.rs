//! Fase 8.5: componentes interactivos con estado local.

use kairux::app::{AppConfig, Application};
use kairux::gallery::{GalleryApp, GalleryScreen};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, PointerButton, Runtime};
use kairux::widgets::{
    BuildContext, Checkbox, Column, CounterWidget, ExpandableTile, RadioGroup, RadioState,
    SelectableChip, Slider, SliderState, Switch, Text, WidgetKey,
};
use kairux::{Button, ButtonId, Color, Frame, View};

const PRIMARY: Color = Color(30, 100, 220);

fn config() -> AppConfig {
    "width = 320\nheight = 300\ntheme = light\nfont = roboto"
        .parse()
        .unwrap()
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("test", name)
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
    panic!("botón {id:?} no encontrado");
}

fn click<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) {
    let (x, y) = find_point(runtime, id);
    runtime.pointer_down(x, y);
    assert!(runtime.pointer_up(x, y), "click en {id:?}");
    runtime.render().unwrap();
}

// --- Checkbox / Switch ---

struct TogglesApp {
    order: Vec<WidgetKey>,
    clicks: Vec<ButtonId>,
}

impl TogglesApp {
    fn new() -> Self {
        Self {
            order: vec![key("a"), key("b")],
            clicks: Vec::new(),
        }
    }
}

impl Application for TogglesApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut column = Column::new().spacing(8);
        for widget_key in &self.order {
            let id = if widget_key.name() == "a" {
                ButtonId(201)
            } else {
                ButtonId(202)
            };
            column = column.child(
                Checkbox::new(widget_key.clone(), id)
                    .label(widget_key.name().to_string())
                    .build(ctx),
            );
        }
        column = column
            .child(
                Switch::new(key("sw"), ButtonId(204))
                    .label("Interruptor")
                    .build(ctx),
            )
            .child(
                Checkbox::new(key("off"), ButtonId(203))
                    .label("Deshabilitado")
                    .initial(true)
                    .enabled(false)
                    .build(ctx),
            )
            .child(Button::new("Reordenar").id(ButtonId(90)));
        column.build()
    }

    fn on_click(&mut self, id: ButtonId) {
        self.clicks.push(id);
        if id == ButtonId(90) {
            self.order.reverse();
        }
    }
}

#[test]
fn checkbox_toggles_independently_and_survives_reorder() {
    let mut runtime = Runtime::new(config(), TogglesApp::new()).unwrap();
    assert_eq!(runtime.widget_state::<bool>(&key("a")), Some(&false));

    click(&mut runtime, ButtonId(201));
    assert_eq!(runtime.widget_state::<bool>(&key("a")), Some(&true));
    assert_eq!(runtime.widget_state::<bool>(&key("b")), Some(&false));
    assert!(
        runtime.frame().pixels().contains(&PRIMARY),
        "indicador marcado visible"
    );

    click(&mut runtime, ButtonId(90)); // reordenar
    assert_eq!(runtime.widget_state::<bool>(&key("a")), Some(&true));
    assert_eq!(runtime.widget_state::<bool>(&key("b")), Some(&false));

    click(&mut runtime, ButtonId(201));
    assert_eq!(runtime.widget_state::<bool>(&key("a")), Some(&false));
    assert!(
        !runtime.application().clicks.contains(&ButtonId(201)),
        "el binding consume el click: no llega a on_click"
    );
}

#[test]
fn switch_toggles_and_disabled_controls_never_change() {
    let mut runtime = Runtime::new(config(), TogglesApp::new()).unwrap();
    click(&mut runtime, ButtonId(204));
    assert_eq!(runtime.widget_state::<bool>(&key("sw")), Some(&true));

    // El deshabilitado no tiene botón: ningún punto lo pulsa.
    let (width, height) = runtime.dimensions();
    for y in (0..height).step_by(3) {
        for x in (0..width).step_by(3) {
            runtime.pointer_down(x, y);
            assert_ne!(runtime.pressed_button(), Some(ButtonId(203)));
            runtime.pointer_cancel();
        }
    }
    assert_eq!(runtime.widget_state::<bool>(&key("off")), Some(&true));

    // Suspensión: sin mutaciones; al reanudar el estado sigue.
    let (x, y) = find_point(&mut runtime, ButtonId(204));
    runtime.pause().unwrap();
    assert!(!runtime.pointer_down(x, y));
    runtime.resume().unwrap();
    assert_eq!(runtime.widget_state::<bool>(&key("sw")), Some(&true));
}

// --- RadioGroup ---

struct RadioApp {
    include_b: bool,
}

impl Application for RadioApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut group = RadioGroup::new(key("radio"), ButtonId(210))
            .option("a", Text::new("A"))
            .initial("a");
        if self.include_b {
            group = group.option("b", Text::new("B"));
        }
        group = group.disabled_option("c", Text::new("C deshabilitada"));
        Column::new()
            .spacing(8)
            .child(group.build(ctx))
            .child(Button::new("Alternar B").id(ButtonId(90)))
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == ButtonId(90) {
            self.include_b = !self.include_b;
        }
    }
}

fn radio_selected<A: Application>(runtime: &Runtime<A>) -> Option<String> {
    runtime
        .widget_state::<RadioState>(&key("radio"))
        .and_then(|s| s.selected().map(str::to_string))
}

#[test]
fn radio_group_is_exclusive_and_disabled_is_inert() {
    let mut runtime = Runtime::new(config(), RadioApp { include_b: true }).unwrap();
    assert_eq!(radio_selected(&runtime).as_deref(), Some("a"));

    let (x, y) = find_point(&mut runtime, ButtonId(211));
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
    assert!(up.rebuilt);
    assert_eq!(radio_selected(&runtime).as_deref(), Some("b"));

    // Re-click en la misma opción: sin cambio efectivo ni rebuild.
    let (x, y) = find_point(&mut runtime, ButtonId(211));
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
    assert!(!up.rebuilt, "selección repetida no cambia nada");

    // La opción deshabilitada (id 212) nunca se pulsa.
    let (width, height) = runtime.dimensions();
    for yy in (0..height).step_by(3) {
        for xx in (0..width).step_by(3) {
            runtime.pointer_down(xx, yy);
            assert_ne!(runtime.pressed_button(), Some(ButtonId(212)));
            runtime.pointer_cancel();
        }
    }

    // Eliminar la opción seleccionada: su valor se conserva en
    // el estado (documentado) y ninguna opción se pinta marcada
    // hasta reaparecer; al volver, sigue seleccionada.
    click(&mut runtime, ButtonId(90));
    runtime.render().unwrap();
    assert_eq!(radio_selected(&runtime).as_deref(), Some("b"));
    click(&mut runtime, ButtonId(90));
    assert_eq!(radio_selected(&runtime).as_deref(), Some("b"));
}

// --- SelectableChip / ExpandableTile ---

struct ChipsApp {
    clicks: Vec<ButtonId>,
}

impl Application for ChipsApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        Column::new()
            .spacing(8)
            .child(
                SelectableChip::new(key("chip-a"), ButtonId(221), "Alpha")
                    .initial(true)
                    .build(ctx),
            )
            .child(SelectableChip::new(key("chip-b"), ButtonId(222), "Beta").build(ctx))
            .child(
                ExpandableTile::new(key("exp"), ButtonId(230))
                    .title(Text::new("Panel"))
                    .content(Button::new("Dentro").id(ButtonId(231)))
                    .build(ctx),
            )
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        self.clicks.push(id);
    }
}

#[test]
fn selectable_chips_toggle_independently() {
    let mut runtime = Runtime::new(config(), ChipsApp { clicks: Vec::new() }).unwrap();
    assert_eq!(runtime.widget_state::<bool>(&key("chip-a")), Some(&true));
    click(&mut runtime, ButtonId(222));
    assert_eq!(runtime.widget_state::<bool>(&key("chip-b")), Some(&true));
    click(&mut runtime, ButtonId(221));
    assert_eq!(runtime.widget_state::<bool>(&key("chip-a")), Some(&false));
    assert_eq!(runtime.widget_state::<bool>(&key("chip-b")), Some(&true));
}

#[test]
fn expandable_tile_reveals_content_and_its_button() {
    let mut runtime = Runtime::new(config(), ChipsApp { clicks: Vec::new() }).unwrap();
    // Contraído: el botón interior no es pulsable en ningún punto.
    let (width, height) = runtime.dimensions();
    for y in (0..height).step_by(3) {
        for x in (0..width).step_by(3) {
            runtime.pointer_down(x, y);
            assert_ne!(runtime.pressed_button(), Some(ButtonId(231)));
            runtime.pointer_cancel();
        }
    }
    click(&mut runtime, ButtonId(230));
    assert_eq!(runtime.widget_state::<bool>(&key("exp")), Some(&true));
    click(&mut runtime, ButtonId(231));
    assert!(runtime.application().clicks.contains(&ButtonId(231)));
    click(&mut runtime, ButtonId(230));
    assert_eq!(runtime.widget_state::<bool>(&key("exp")), Some(&false));
}

// --- Slider ---

struct SliderApp {
    clicks: Vec<ButtonId>,
    disabled: bool,
}

impl Application for SliderApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        Column::new()
            .spacing(8)
            .stretch()
            .child(
                Slider::new(key("vol"), ButtonId(240))
                    .range(0.0, 100.0)
                    .step(5.0)
                    .initial(25.0)
                    .enabled(!self.disabled)
                    .build(ctx),
            )
            .child(Button::new("Otro").id(ButtonId(241)))
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        self.clicks.push(id);
    }
}

fn slider_value(runtime: &Runtime<SliderApp>) -> f32 {
    runtime
        .widget_state::<SliderState>(&key("vol"))
        .map(|s| s.value())
        .unwrap_or(f32::NAN)
}

fn slider_rect(runtime: &Runtime<SliderApp>) -> (usize, usize, usize, usize) {
    let (_id, rect) = runtime.frame().pressed_area().expect("área presionada");
    rect
}

#[test]
fn slider_tap_drag_clamp_and_release() {
    let mut runtime = Runtime::new(
        config(),
        SliderApp {
            clicks: Vec::new(),
            disabled: false,
        },
    )
    .unwrap();
    assert_eq!(slider_value(&runtime), 25.0);

    // Down: captura y salto a la posición (snap a 5).
    let (x, y) = find_point(&mut runtime, ButtonId(240));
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
    let (rx, _ry, rw, _rh) = slider_rect(&runtime);
    assert!(rw > 50, "rect del slider: {rw}px");
    // Move al extremo derecho (incluso fuera del rect): clampa a 100.
    let outcome = runtime
        .dispatch(Event::PointerMove {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rx + rw + 40,
            y,
        })
        .unwrap();
    assert!(outcome.render_needed);
    assert_eq!(slider_value(&runtime), 100.0);
    // Move a la izquierda del rect: clampa a 0.
    runtime
        .dispatch(Event::PointerMove {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: 0,
            y,
        })
        .unwrap();
    assert_eq!(slider_value(&runtime), 0.0);
    // Up: libera sin click (on_click no ve el 240).
    runtime
        .dispatch(Event::PointerUp {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: 0,
            y,
        })
        .unwrap();
    assert_eq!(runtime.pressed_button(), None);
    assert!(
        !runtime.application().clicks.contains(&ButtonId(240)),
        "el arrastre del slider no es click"
    );
    // Move sin captura: sin efecto.
    runtime
        .dispatch(Event::PointerMove {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rx + rw,
            y,
        })
        .unwrap();
    assert_eq!(slider_value(&runtime), 0.0);
}

#[test]
fn slider_cancel_keeps_last_value_and_releases() {
    let mut runtime = Runtime::new(
        config(),
        SliderApp {
            clicks: Vec::new(),
            disabled: false,
        },
    )
    .unwrap();
    let (x, y) = find_point(&mut runtime, ButtonId(240));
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
    let (rx, _ry, rw, _rh) = slider_rect(&runtime);
    runtime
        .dispatch(Event::PointerMove {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rx + rw / 2,
            y,
        })
        .unwrap();
    let at_half = slider_value(&runtime);
    assert!(
        (45.0..=55.0).contains(&at_half),
        "valor central ~50: {at_half}"
    );
    runtime
        .dispatch(Event::PointerCancel {
            pointer: kairux::runtime::PointerId::PRIMARY,
            time_us: 0,
        })
        .unwrap();
    assert_eq!(
        slider_value(&runtime),
        at_half,
        "cancelar no revierte ni avanza"
    );
    assert_eq!(runtime.pressed_button(), None);
}

#[test]
fn slider_disabled_and_initial_normalization() {
    let mut runtime = Runtime::new(
        config(),
        SliderApp {
            clicks: Vec::new(),
            disabled: true,
        },
    )
    .unwrap();
    let (width, height) = runtime.dimensions();
    for y in (0..height).step_by(3) {
        for x in (0..width).step_by(3) {
            runtime.pointer_down(x, y);
            assert_ne!(runtime.pressed_button(), Some(ButtonId(240)));
            runtime.pointer_cancel();
        }
    }
    assert_eq!(
        slider_value(&runtime),
        25.0,
        "deshabilitado: valor inicial intacto"
    );

    // Normalización en la primera construcción.
    struct NormApp;
    impl Application for NormApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut store = kairux::widgets::StateStore::default();
            let mut ctx = BuildContext::new(&mut store);
            self.build_with_context(theme, &mut ctx)
        }
        fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
            Column::new()
                .child(
                    Slider::new(key("nan"), ButtonId(242))
                        .range(10.0, 20.0)
                        .initial(f32::NAN)
                        .build(ctx),
                )
                .child(
                    Slider::new(key("big"), ButtonId(243))
                        .range(10.0, 20.0)
                        .initial(999.0)
                        .build(ctx),
                )
                .child(
                    Slider::new(key("step"), ButtonId(244))
                        .range(0.0, 10.0)
                        .step(3.0)
                        .initial(5.0)
                        .build(ctx),
                )
                .build()
        }
    }
    let runtime = Runtime::new(config(), NormApp).unwrap();
    let value_of = |name: &str| {
        runtime
            .widget_state::<SliderState>(&key(name))
            .map(|s| s.value())
    };
    assert_eq!(value_of("nan"), Some(10.0));
    assert_eq!(value_of("big"), Some(20.0));
    assert_eq!(value_of("step"), Some(6.0), "snap de 5 con paso 3 desde 0");
}

#[test]
fn controls_render_at_fractional_densities() {
    // Exact-color assertions are CPU-rasterizer specific;
    // Auto may resolve to GPU on this machine (06F).
    let cpu_config: AppConfig =
        "width = 320\nheight = 300\ntheme = light\nfont = roboto\nbackend = cpu"
            .parse()
            .unwrap();
    let mut runtime = Runtime::new(
        cpu_config,
        SliderApp {
            clicks: Vec::new(),
            disabled: false,
        },
    )
    .unwrap();
    for density in [1.0f32, 2.0, 2.75] {
        runtime.resize_with_density_f32(320, 300, density).unwrap();
        runtime.render().unwrap();
        assert!(
            runtime.frame().pixels().contains(&PRIMARY),
            "thumb/fill visibles a densidad {density}"
        );
    }
}

#[test]
fn gallery_interactive_screen_drives_real_controls() {
    let config: AppConfig = "width = 640\nheight = 1000\ntheme = light\nfont = roboto"
        .parse()
        .unwrap();
    let mut runtime = Runtime::new(config, GalleryApp::new()).unwrap();
    click(&mut runtime, GalleryScreen::Interactive.nav_id());
    assert_eq!(runtime.application().screen(), GalleryScreen::Interactive);

    click(&mut runtime, ButtonId(201));
    assert_eq!(
        runtime.widget_state::<bool>(&WidgetKey::new("gallery-interactive", "check-a")),
        Some(&true)
    );

    // Slider de la galería: está bajo el pliegue; se desplaza
    // la pantalla (scroll de la categoría) antes de buscarlo.
    for _ in 0..3 {
        runtime
            .dispatch(Event::Scroll {
                x: 320,
                y: 500,
                delta: 200,
                horizontal_delta: 0,
            })
            .unwrap();
        runtime.render().unwrap();
    }
    let (x, y) = find_point(&mut runtime, ButtonId(240));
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
    let (_id, rect) = runtime.frame().pressed_area().unwrap();
    runtime
        .dispatch(Event::PointerMove {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rect.0 + rect.2,
            y,
        })
        .unwrap();
    runtime
        .dispatch(Event::PointerUp {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rect.0 + rect.2,
            y,
        })
        .unwrap();
    let slider_key = WidgetKey::new("gallery-interactive", "slider");
    assert_eq!(
        runtime
            .widget_state::<SliderState>(&slider_key)
            .map(|s| s.value()),
        Some(100.0)
    );
    let _ = CounterWidget::new(WidgetKey::root("x"), ButtonId(1));
    let _ = Frame::new(1, 1, CLEAR);
}

const CLEAR: Color = Color(0, 0, 0);

// --- Slider inside a vertical scroll (06A gesture arbitration) ---

struct SliderInScrollApp;

impl Application for SliderInScrollApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut column = Column::new().spacing(8);
        column = column.child(
            Slider::new(key("vol"), ButtonId(260))
                .range(0.0, 100.0)
                .initial(0.0)
                .build(ctx),
        );
        for i in 0..40 {
            column = column.child(Text::new(format!("row {i}")).build());
        }
        kairux::widgets::VerticalScroll::new(kairux::ScrollId(9))
            .child(column.build())
            .build()
    }
}

#[test]
fn slider_drag_wins_over_scroll_and_scroll_wins_outside() {
    let mut runtime = Runtime::new(
        "width = 320\nheight = 300\ntheme = light\nfont = roboto"
            .parse()
            .unwrap(),
        SliderInScrollApp,
    )
    .unwrap();
    let scroll_id = kairux::ScrollId(9);
    let down = |runtime: &mut Runtime<SliderInScrollApp>, x: usize, y: usize| {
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
    };
    let move_to = |runtime: &mut Runtime<SliderInScrollApp>, x: usize, y: usize| {
        runtime
            .dispatch(Event::PointerMove {
                button: PointerButton::Primary,
                pointer: kairux::runtime::PointerId::PRIMARY,
                device: kairux::runtime::PointerDevice::Mouse,
                time_us: 0,
                modifiers: Default::default(),
                x,
                y,
            })
            .unwrap();
    };
    let up = |runtime: &mut Runtime<SliderInScrollApp>, x: usize, y: usize| {
        runtime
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
    };
    let value = |runtime: &Runtime<SliderInScrollApp>| {
        runtime
            .widget_state::<SliderState>(&key("vol"))
            .map(|s| s.value())
            .unwrap_or(f32::NAN)
    };

    // Horizontal drag starting on the slider: the capture
    // owns the gesture — the value follows x and the scroll
    // offset does not move.
    let (sx, sy) = find_point(&mut runtime, ButtonId(260));
    down(&mut runtime, sx, sy);
    assert!(
        runtime.pointer_capture_active(),
        "slider must capture the pointer inside scroll"
    );
    let offset_before = runtime.frame().scroll_offset(scroll_id);
    move_to(&mut runtime, sx + 120, sy);
    assert!(value(&runtime) > 0.0, "horizontal drag moves the slider");
    assert_eq!(runtime.frame().scroll_offset(scroll_id), offset_before);
    up(&mut runtime, sx + 120, sy);
    assert!(!runtime.pointer_capture_active());

    // Scroll starting away from the slider scrolls the
    // container and leaves the slider value untouched.
    let value_before = value(&runtime);
    runtime
        .dispatch(Event::Scroll {
            x: 160,
            y: 250,
            delta: 60,
            horizontal_delta: 0,
        })
        .unwrap();
    assert!(
        runtime.frame().scroll_offset(scroll_id) > offset_before,
        "scroll outside the slider scrolls the container"
    );
    assert_eq!(value(&runtime), value_before);
}
