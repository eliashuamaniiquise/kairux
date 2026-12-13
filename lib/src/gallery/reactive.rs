//! Phase 07E gallery screen: reactive signals, derived
//! values, batched updates, background tasks (async
//! states, cancellation), shared services and navigation
//! with persistent reactive state. Buttons 1200..=1299
//! belong to this screen.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::GalleryApp;
use super::{responsive_row, section, wrapped_text};
use crate::material::MaterialTheme;
use crate::runtime::{AsyncValue, CancellationToken, TaskHandle, TaskHub};
use crate::widgets::{
    BuildContext, Button, Column, ComponentVariant, Computed, Navigator, Row, Signal, WidgetKey,
};
use crate::{ButtonId, View};

/// Shared-service demo instance (provided into a subtree).
pub struct DemoService {
    hits: AtomicUsize,
}

#[derive(Clone, Debug, PartialEq)]
enum DemoScreen {
    Root,
    Detail,
}

struct DemoState {
    counter: Signal<i64>,
    name: Signal<String>,
    derived: Computed<String>,
    async_value: Signal<AsyncValue<String>>,
    task: Mutex<Option<TaskHandle<String>>>,
    hub: Mutex<Option<Arc<TaskHub>>>,
    service: Arc<DemoService>,
    nav: Navigator<DemoScreen>,
}

impl DemoState {
    fn new() -> Self {
        let counter = Signal::new(0i64);
        let name = Signal::new(String::new());
        let (counter2, name2) = (counter.clone(), name.clone());
        let derived = Computed::new(
            vec![
                Arc::new(counter.clone()) as Arc<dyn crate::SignalSource>,
                Arc::new(name.clone()) as Arc<dyn crate::SignalSource>,
            ],
            move || {
                let who = name2.get();
                let who = if who.is_empty() { "nadie" } else { &who };
                let value = counter2.get();
                format!(
                    "{who} tiene {value} ({})",
                    if value % 2 == 0 { "par" } else { "impar" }
                )
            },
        );
        Self {
            counter,
            name,
            derived,
            async_value: Signal::new(AsyncValue::Idle),
            task: Mutex::new(None),
            hub: Mutex::new(None),
            service: Arc::new(DemoService {
                hits: AtomicUsize::new(0),
            }),
            nav: Navigator::new(DemoScreen::Root),
        }
    }

    fn spawn(&self, fail: bool) -> bool {
        let Some(hub) = self.hub.lock().unwrap().clone() else {
            return false;
        };
        let signal = self.async_value.clone();
        let handle = hub.spawn_into(&signal, move |token: CancellationToken| {
            for _ in 0..40 {
                if token.is_cancelled() {
                    return Err("cancelled".to_string());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            if fail {
                Err("falló a propósito".to_string())
            } else {
                Ok("hecho".to_string())
            }
        });
        *self
            .task
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handle);
        true
    }
}

fn demo_key() -> WidgetKey {
    WidgetKey::new("gallery-reactive", "demo")
}

struct Counter {
    name: &'static str,
    step: u32,
    total: Signal<u32>,
}

impl Counter {
    fn new(name: &'static str, step: u32, total: Signal<u32>) -> Self {
        Self { name, step, total }
    }
}

impl crate::CtxWidget for Counter {
    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        ctx.with_component(self.name, |ctx| {
            let value = ctx.signal(&ctx.local_key("count"), || 0u32);
            let count = ctx.observe(&value);
            let label = format!("{}: {count} (+{})", self.name, self.step);
            crate::ui!(ctx; Button(label) {
                on_click: move || {
                    value.update(|n| *n += self.step);
                    self.total.update(|n| *n += self.step);
                }
            })
        })
    }
}

fn keyed_counters(theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    ctx.with_component("gallery-counters", |ctx| {
        let total = ctx.signal(&ctx.local_key("total"), || 0u32);
        let reverse = ctx.signal(&ctx.local_key("reverse"), || false);
        let visible = ctx.signal(&ctx.local_key("visible"), || true);
        let show = ctx.observe(&visible);
        let mut items = [("Amber", 1), ("Blue", 2)];
        if ctx.observe(&reverse) {
            items.reverse();
        }
        let sum = ctx.observe(&total);
        let toggle = if show { "Remove Blue" } else { "Restore Blue" };
        let content = crate::ui!(ctx; Column {
            spacing: 6,
            Text(format!("Shared total: {sum}"))
            for (name, step) in items {
                if show || name != "Blue" {
                    Counter(name, step, total.clone())
                }
            }
            Button("Reverse order") {
                on_click: move || reverse.update(|v| *v = !*v)
            }
            Button(toggle) {
                on_click: move || visible.update(|v| *v = !*v)
            }
        });
        section(theme, "Keyed counters",
            "Reverse to keep each count. Restoring Blue resets only its local count.", content)
    })
}

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let _ = app;
    ctx.set_theme(theme.clone());
    let key = demo_key();

    let hub = ctx.tasks();
    let (counter, derived, async_value, service, on_detail) = {
        let state = ctx.state::<DemoState>(&key, DemoState::new);
        if state.hub.lock().unwrap().is_none() {
            *state.hub.lock().unwrap() = Some(hub);
        }
        (
            state.counter.clone(),
            state.derived.clone(),
            state.async_value.clone(),
            state.service.clone(),
            state.nav.current() == &DemoScreen::Detail,
        )
    };

    ctx.bind_back(key.clone(), |state: &mut DemoState| {
        state.nav.pop().is_some()
    });
    ctx.bind_button(ButtonId(1200), key.clone(), |state: &mut DemoState| {
        state.counter.update(|value| *value += 1);
        true
    });
    ctx.bind_button(ButtonId(1201), key.clone(), |state: &mut DemoState| {
        state.counter.update(|value| *value -= 1);
        true
    });
    ctx.bind_button(ButtonId(1202), key.clone(), |state: &mut DemoState| {
        // Batched: three effective updates, one rebuild.
        state.counter.update(|value| *value += 1);
        state.counter.update(|value| *value += 1);
        state.counter.update(|value| *value += 1);
        true
    });
    ctx.bind_button(ButtonId(1203), key.clone(), |state: &mut DemoState| {
        state.name.set("Kairux".to_string());
        true
    });
    ctx.bind_button(ButtonId(1204), key.clone(), |state: &mut DemoState| {
        state.name.set(String::new());
        true
    });
    ctx.bind_button(ButtonId(1210), key.clone(), |state: &mut DemoState| {
        state.spawn(false)
    });
    ctx.bind_button(ButtonId(1211), key.clone(), |state: &mut DemoState| {
        state.spawn(true)
    });
    ctx.bind_button(ButtonId(1212), key.clone(), |state: &mut DemoState| {
        let handle = state
            .task
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        match handle {
            Some(handle) => {
                handle.cancel();
                true
            }
            None => false,
        }
    });
    ctx.bind_button(ButtonId(1213), key.clone(), |state: &mut DemoState| {
        state.service.hits.fetch_add(1, Ordering::SeqCst);
        true
    });
    ctx.bind_button(ButtonId(1214), key.clone(), |state: &mut DemoState| {
        state.nav.push(DemoScreen::Detail);
        true
    });
    ctx.bind_button(ButtonId(1215), key.clone(), |state: &mut DemoState| {
        let _ = state.nav.pop();
        true
    });

    let count = ctx.observe(&counter);
    let derived_text = ctx.observe_computed(&derived);
    let async_state = ctx.observe(&async_value);
    let async_label = match &async_state {
        AsyncValue::Idle => "idle".to_string(),
        AsyncValue::Loading => "loading…".to_string(),
        AsyncValue::Success(value) => format!("ok: {value}"),
        AsyncValue::Error(message) => format!("error: {message}"),
        AsyncValue::Cancelled => "cancelled".to_string(),
    };
    let service_hits = ctx.with_service(service.clone(), |ctx| {
        ctx.service::<DemoService>()
            .map(|service| service.hits.load(Ordering::SeqCst))
    });
    let root_service = ctx.service::<DemoService>().is_some();

    let button = |id: u64, label: &str, variant: ComponentVariant| {
        Button::new(label)
            .id(ButtonId(id))
            .variant_with_theme(theme, variant)
            .build()
    };

    Column::new()
        .spacing(16)
        .stretch()
        .child(keyed_counters(theme, ctx))
        .child(section(
            theme,
            "Contador reactivo y derivado",
            "El valor derivado se recalcula solo cuando cambia una dependencia; los updates iguales no notifican.",
            Column::new()
                .spacing(6)
                .child(wrapped_text(theme, format!("Contador: {count}")))
                .child(theme.styled_text(
                    derived_text,
                    theme.typography.body,
                    theme.colors.on_surface,
                ))
                .child(
                    responsive_row(
                        ctx,
                        vec![
                            button(1200, "+1", ComponentVariant::Primary),
                            button(1201, "-1", ComponentVariant::Secondary),
                            button(1202, "Batch +3", ComponentVariant::Ghost),
                            button(1203, "Nombre", ComponentVariant::Ghost),
                            button(1204, "Sin nombre", ComponentVariant::Ghost),
                        ],
                    ),
                ),
        ))
        .child(section(
            theme,
            "Tarea en segundo plano",
            "La interfaz no bloquea: Loading inmediato, resultado al despertar el Runtime, cancelación cooperativa.",
            Column::new()
                .spacing(6)
                .child(wrapped_text(theme, format!("Estado async: {async_label}")))
                .child(
                    responsive_row(
                        ctx,
                        vec![
                            button(1210, "Tarea OK", ComponentVariant::Primary),
                            button(1211, "Tarea error", ComponentVariant::Danger),
                            button(1212, "Cancelar", ComponentVariant::Ghost),
                        ],
                    ),
                ),
        ))
        .child(section(
            theme,
            "Servicio compartido (subárbol)",
            "La misma instancia se resuelve dentro del scope; fuera no existe (sin contenedor global).",
            Column::new()
                .spacing(6)
                .child(wrapped_text(theme, format!(
                    "Hits en scope: {} · servicio en raíz visible: {root_service}",
                    service_hits.unwrap_or(0)
                )))
                .child(button(
                    1213,
                    "Golpear servicio",
                    ComponentVariant::Secondary,
                )),
        ))
        .child(section(
            theme,
            "Navegación con estado persistente",
            "Detail es una ruta empujada del Navigator; contador y tarea sobreviven al ir y volver.",
            Column::new()
                .spacing(6)
                .child(wrapped_text(theme, format!(
                    "Pantalla actual: {}",
                    if on_detail { "Detail" } else { "Root" }
                )))
                .child(
                    Row::new()
                        .spacing(8)
                        .child(button(1214, "Push Detail", ComponentVariant::Primary))
                        .child(button(1215, "Pop (o Back)", ComponentVariant::Ghost)),
                ),
        ))
        .build()
}
