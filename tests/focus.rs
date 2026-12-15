//! Fase 8.7.1: Focus Manager — identidad, registro, traversal,
//! lifecycle, VirtualList y captura independiente.

use kairux::app::{AppConfig, Application};
use kairux::gallery::{GalleryApp, GalleryScreen};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, PointerButton, Runtime};
use kairux::widgets::{
    BuildContext, Column, CounterState, CounterWidget, Focusable, Row, Slider, SliderState, Text,
    VirtualList, WidgetKey,
};
use kairux::{Button, ButtonId, Color, ScrollId, View};

const PRIMARY: Color = Color(30, 100, 220);

fn config() -> AppConfig {
    "width = 400\nheight = 400\ntheme = light\nfont = roboto"
        .parse()
        .unwrap()
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("focus-test", name)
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
    assert!(runtime.pointer_up(x, y));
    runtime.render().unwrap();
}

/// Tres destinos A/B/C (C deshabilitado en algunas variantes vía flag).
struct FocusApp {
    include_c: bool,
    remove_a: bool,
    reverse: bool,
    slider_focus: bool,
}

impl Default for FocusApp {
    fn default() -> Self {
        Self {
            include_c: true,
            remove_a: false,
            reverse: false,
            slider_focus: false,
        }
    }
}

impl Application for FocusApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut names: Vec<&str> = vec!["a", "b"];
        if self.include_c {
            names.push("c");
        }
        if self.reverse {
            names.reverse();
        }
        let mut column = Column::new().spacing(8);
        for name in &names {
            if self.remove_a && *name == "a" {
                continue;
            }
            let id = ButtonId(match *name {
                "a" => 411,
                "b" => 412,
                _ => 413,
            });
            column = column.child(
                Focusable::new(key(name))
                    .button_id(id)
                    .padding(8)
                    .child(
                        Row::new()
                            .spacing(8)
                            .child(Text::new(format!("Destino {name}")))
                            .child(Button::new("Tocar").id(id)),
                    )
                    .build(ctx),
            );
        }
        if self.include_c && !self.remove_a {
            column = column.child(
                Focusable::new(key("off"))
                    .enabled(false)
                    .padding(8)
                    .child(Text::new("Deshabilitado"))
                    .build(ctx),
            );
        }
        if self.slider_focus {
            column = column.child(
                Slider::new(key("slider"), ButtonId(420))
                    .range(0.0, 100.0)
                    .initial(10.0)
                    .build(ctx),
            );
        }
        column.build()
    }
}

fn focused_name(runtime: &Runtime<FocusApp>) -> Option<String> {
    runtime.focused_widget().map(|k| k.name().to_string())
}

#[test]
fn request_transfer_clear_and_traversal() {
    let mut runtime = Runtime::new(config(), FocusApp::default()).unwrap();
    assert_eq!(runtime.focused_widget(), None);
    assert_eq!(
        runtime.focus_destination_count(),
        4,
        "a, b, c y off registrados"
    );

    assert!(runtime.request_focus(&key("a")).unwrap());
    assert_eq!(focused_name(&runtime).as_deref(), Some("a"));
    // Repetida: sin cambio ni invalidación.
    assert!(!runtime.request_focus(&key("a")).unwrap());
    assert_eq!(
        runtime.pending_invalidation(),
        kairux::runtime::Invalidation::Rebuild
    );
    runtime.flush().unwrap();

    // Siguiente salta al próximo habilitado; al final se detiene (sin circular).
    assert!(runtime.focus_next().unwrap());
    assert_eq!(focused_name(&runtime).as_deref(), Some("b"));
    assert!(runtime.focus_next().unwrap());
    assert_eq!(focused_name(&runtime).as_deref(), Some("c"));
    assert!(!runtime.focus_next().unwrap(), "sin circular al final");
    assert_eq!(focused_name(&runtime).as_deref(), Some("c"));

    assert!(runtime.focus_previous().unwrap());
    assert_eq!(focused_name(&runtime).as_deref(), Some("b"));

    assert!(runtime.clear_focus().unwrap());
    assert_eq!(runtime.focused_widget(), None);
    assert!(!runtime.clear_focus().unwrap());
    // Desde ninguno: Next va al primero, Previous al último habilitado.
    assert!(runtime.focus_next().unwrap());
    assert_eq!(focused_name(&runtime).as_deref(), Some("a"));
    runtime.clear_focus().unwrap();
    assert!(runtime.focus_previous().unwrap());
    assert_eq!(focused_name(&runtime).as_deref(), Some("c"));
}

#[test]
fn invalid_and_disabled_requests_are_errors() {
    let mut runtime = Runtime::new(config(), FocusApp::default()).unwrap();
    let missing = runtime.request_focus(&key("nope"));
    assert!(
        matches!(missing, Err(kairux::runtime::FocusError::NotFound(_))),
        "{missing:?}"
    );
    let disabled = runtime.request_focus(&key("off"));
    assert!(
        matches!(disabled, Err(kairux::runtime::FocusError::Disabled(_))),
        "{disabled:?}"
    );
    assert_eq!(runtime.focused_widget(), None);
}

#[test]
fn pointer_on_associated_button_requests_focus() {
    let mut runtime = Runtime::new(config(), FocusApp::default()).unwrap();
    click(&mut runtime, ButtonId(412));
    assert_eq!(focused_name(&runtime).as_deref(), Some("b"));
    // Apariencia real: el borde de enfocado (azul primario) está pintado.
    assert!(
        runtime.frame().pixels().contains(&PRIMARY),
        "el destino enfocado se pinta distinto"
    );
    // PointerCancel no libera el foco lógico.
    let (x, y) = find_point(&mut runtime, ButtonId(411));
    runtime.pointer_down(x, y);
    runtime.pointer_cancel();
    assert_eq!(focused_name(&runtime).as_deref(), Some("a"));
}

#[test]
fn removal_clears_focus_without_transfer_and_reinsertion_is_clean() {
    let mut runtime = Runtime::new(config(), FocusApp::default()).unwrap();
    runtime.request_focus(&key("a")).unwrap();
    runtime.flush().unwrap();
    runtime
        .update(|app| {
            app.remove_a = true;
            true
        })
        .unwrap();
    runtime.flush().unwrap();
    assert_eq!(
        runtime.focused_widget(),
        None,
        "al desaparecer el destino, el foco se libera (sin transferir)"
    );

    runtime
        .update(|app| {
            app.remove_a = false;
            true
        })
        .unwrap();
    runtime.flush().unwrap();
    assert_eq!(
        runtime.focused_widget(),
        None,
        "reinsertar no restaura foco solo"
    );
    assert!(runtime.request_focus(&key("a")).unwrap());
}

#[test]
fn reorder_follows_key_not_position() {
    let mut runtime = Runtime::new(config(), FocusApp::default()).unwrap();
    runtime.request_focus(&key("b")).unwrap();
    runtime.flush().unwrap();
    runtime
        .update(|app| {
            app.reverse = true;
            true
        })
        .unwrap();
    runtime.flush().unwrap();
    assert_eq!(focused_name(&runtime).as_deref(), Some("b"));
    // El orden de traversal ahora es c, b, a.
    assert!(runtime.focus_next().unwrap());
    assert_eq!(focused_name(&runtime).as_deref(), Some("a"));
}

#[test]
fn suspension_preserves_logical_focus_and_blocks_requests() {
    let mut runtime = Runtime::new(config(), FocusApp::default()).unwrap();
    runtime.request_focus(&key("b")).unwrap();
    runtime.flush().unwrap();
    runtime.pause().unwrap();
    assert_eq!(focused_name(&runtime).as_deref(), Some("b"), "conservado");
    assert!(
        !runtime.request_focus(&key("a")).unwrap(),
        "suspendido: no-op"
    );
    assert!(!runtime.focus_next().unwrap());
    runtime.resume().unwrap();
    assert_eq!(focused_name(&runtime).as_deref(), Some("b"));
    assert!(runtime.focus_next().unwrap());
    assert_eq!(focused_name(&runtime).as_deref(), Some("c"));

    runtime.terminate().unwrap();
    assert_eq!(runtime.focused_widget(), None);
    assert!(matches!(
        runtime.request_focus(&key("a")),
        Err(kairux::runtime::FocusError::Terminated)
    ));
}

#[test]
fn failed_build_keeps_previous_registry_and_focus() {
    struct DupeFocusApp {
        dupe: bool,
    }
    impl Application for DupeFocusApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut store = kairux::widgets::StateStore::default();
            let mut ctx = BuildContext::new(&mut store);
            self.build_with_context(theme, &mut ctx)
        }
        fn build_with_context(&self, _t: &MaterialTheme, ctx: &mut BuildContext) -> View {
            let mut column = Column::new()
                .child(Button::new("Duplicar").id(ButtonId(90)))
                .child(Focusable::new(key("a")).child(Text::new("A")).build(ctx));
            if self.dupe {
                column = column.child(Focusable::new(key("a")).child(Text::new("A2")).build(ctx));
            }
            column.build()
        }
        fn on_click(&mut self, id: ButtonId) {
            if id == ButtonId(90) {
                self.dupe = true;
            }
        }
    }
    let mut runtime = Runtime::new(config(), DupeFocusApp { dupe: false }).unwrap();
    runtime.request_focus(&key("a")).unwrap();
    runtime.flush().unwrap();
    click(&mut runtime, ButtonId(90));
    assert!(runtime.take_build_error().is_some());
    assert_eq!(
        runtime.focused_widget().map(|k| k.name()),
        Some("a"),
        "el registro anterior y el foco se conservan tras el fallo"
    );
    assert_eq!(runtime.focus_destination_count(), 1);
}

// --- VirtualList + foco ---

struct VirtualFocusApp;

impl Application for VirtualFocusApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        Column::new()
            .stretch()
            .child(
                VirtualList::new(WidgetKey::new("v", "focus-list"), ScrollId(80))
                    .item_count(1000)
                    .item_height(48)
                    .height(240)
                    .overscan(2)
                    .item_key(|index| format!("item-{index}"))
                    .item_builder(|index, ctx| {
                        Focusable::new(WidgetKey::new("v-focus-rows", format!("item-{index}")))
                            .button_id(ButtonId(700_000 + index as u64))
                            .padding(6)
                            .child(
                                CounterWidget::new(
                                    WidgetKey::new("v-rows", format!("item-{index}")),
                                    ButtonId(710_000 + index as u64),
                                )
                                .build(ctx),
                            )
                            .build(ctx)
                    })
                    .build(ctx),
            )
            .build()
    }
}

#[test]
fn focus_clears_when_row_leaves_built_window_but_state_retains() {
    let mut runtime = Runtime::new(config(), VirtualFocusApp).unwrap();
    let row0 = WidgetKey::new("v-focus-rows", "item-0");
    assert!(runtime.request_focus(&row0).unwrap());
    runtime.flush().unwrap();

    // Incrementar el contador de la fila 0 (botón 710000).
    click(&mut runtime, ButtonId(710_000));
    assert_eq!(
        runtime
            .widget_state::<CounterState>(&WidgetKey::new("v-rows", "item-0"))
            .map(|s| s.count()),
        Some(1)
    );

    // Desplazar lejos: la fila sale de la ventana construida.
    runtime
        .dispatch(Event::Scroll {
            x: 20,
            y: 100,
            delta: 4800,
            horizontal_delta: 0,
        })
        .unwrap();
    runtime.render().unwrap();
    assert_eq!(
        runtime.focused_widget(),
        None,
        "fuera de la ventana construida el foco lógico se libera"
    );
    // El estado sigue retenido (Bounded retiene fuera de ventana).
    assert_eq!(
        runtime
            .widget_state::<CounterState>(&WidgetKey::new("v-rows", "item-0"))
            .map(|s| s.count()),
        Some(1),
        "retención ≠ montado: el estado persiste, el foco no"
    );

    // Volver arriba: el foco NO se restaura solo.
    runtime
        .dispatch(Event::Scroll {
            x: 20,
            y: 100,
            delta: -4800,
            horizontal_delta: 0,
        })
        .unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.focused_widget(), None);
    assert!(
        runtime.request_focus(&row0).unwrap(),
        "sí puede restaurarse explícitamente"
    );
}

#[test]
fn slider_capture_is_independent_from_focus() {
    let mut runtime = Runtime::new(
        config(),
        FocusApp {
            slider_focus: true,
            ..Default::default()
        },
    )
    .unwrap();
    runtime.request_focus(&key("a")).unwrap();
    runtime.flush().unwrap();

    let (x, y) = find_point(&mut runtime, ButtonId(420));
    runtime.request_focus(&key("a")).unwrap();
    runtime.flush().unwrap();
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
            x: rect.0 + rect.2 - 1,
            y,
        })
        .unwrap();
    assert_eq!(
        focused_name(&runtime).as_deref(),
        Some("a"),
        "el arrastre no mueve el foco"
    );
    let slider_now = runtime
        .widget_state::<SliderState>(&key("slider"))
        .map(|s| s.value())
        .unwrap_or(f32::NAN);
    assert!(
        slider_now >= 95.0,
        "arrastre al extremo derecho: {slider_now}"
    );
    runtime
        .dispatch(Event::PointerUp {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rect.0 + rect.2 - 1,
            y,
        })
        .unwrap();
    assert_eq!(focused_name(&runtime).as_deref(), Some("a"));
}

#[test]
fn gallery_focus_screen_navigates_real_focus() {
    let config: AppConfig = "width = 640\nheight = 1000\ntheme = light\nfont = roboto"
        .parse()
        .unwrap();
    let mut runtime = Runtime::new(config, GalleryApp::new()).unwrap();
    click(&mut runtime, GalleryScreen::FocusInput.nav_id());
    assert_eq!(runtime.application().screen(), GalleryScreen::FocusInput);
    assert!(runtime.focus_destination_count() >= 4);

    click(&mut runtime, ButtonId(401)); // Siguiente (vía take_focus_command)
    assert!(
        runtime.focused_widget().is_some(),
        "Siguiente enfoca el primer destino"
    );
    let first = runtime.focused_widget().cloned();
    click(&mut runtime, ButtonId(402)); // Anterior: vuelve / no cambia si es el primero
    click(&mut runtime, ButtonId(403)); // Limpiar
    assert_eq!(runtime.focused_widget(), None);
    let _ = first;

    click(&mut runtime, kairux::gallery::NAV_BACK_ID);
    assert_eq!(runtime.application().screen(), GalleryScreen::Overview);
}
