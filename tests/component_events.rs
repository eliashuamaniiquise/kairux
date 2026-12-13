use kairux::gallery::{GalleryApp, GalleryScreen};
use kairux::prelude::*;
use kairux::{SemanticsAction, SemanticsNode};
use std::cell::Cell;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn runtime<A: Application>(app: A) -> Runtime<A> {
    Runtime::new(
        "width = 640\nheight = 900\ntheme = light\nfont = roboto\nbackend = cpu"
            .parse()
            .unwrap(),
        app,
    )
    .unwrap()
}

fn node<A: Application>(rt: &Runtime<A>, label: &str) -> SemanticsNode {
    rt.semantics_tree()
        .iter()
        .find(|n| n.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing {label}"))
        .clone()
}

fn click<A: Application>(rt: &mut Runtime<A>, label: &str) {
    let id = node(rt, label).id;
    assert!(rt.perform_semantics_action(id, SemanticsAction::Activate));
    rt.flush().unwrap();
}

#[test]
fn gallery_keyed_counters_reorder_remove_and_reinsert() {
    let mut rt = runtime(GalleryApp::with_screen(GalleryScreen::ReactiveServices));
    let original = node(&rt, "Blue: 0 (+2)");
    click(&mut rt, "Amber: 0 (+1)");
    click(&mut rt, "Blue: 0 (+2)");
    click(&mut rt, "Reverse order");
    let blue = node(&rt, "Blue: 2 (+2)");
    let key = WidgetKey::root("gallery-counters")
        .child("Blue")
        .child("count");
    let orphan = rt.widget_state::<Signal<u32>>(&key).unwrap().clone();
    assert_eq!(blue.button_id, original.button_id);
    assert!(blue.bounds.1 < node(&rt, "Amber: 1 (+1)").bounds.1);
    click(&mut rt, "Remove Blue");
    assert!(rt.widget_state::<Signal<u32>>(&key).is_none());
    orphan.set(77);
    assert_eq!(
        rt.pending_invalidation(),
        kairux::runtime::Invalidation::None
    );
    assert!(!rt.perform_semantics_action(original.id, SemanticsAction::Activate));
    click(&mut rt, "Restore Blue");
    let fresh = node(&rt, "Blue: 0 (+2)");
    assert_ne!(fresh.button_id, original.button_id);
    assert!(!rt.perform_semantics_action(original.id, SemanticsAction::Activate));
    click(&mut rt, "Amber: 1 (+1)");
    node(&rt, "Shared total: 4");
}

#[derive(Default)]
struct Actions {
    step: Cell<usize>,
    mode: Cell<&'static str>,
    hits: Arc<AtomicUsize>,
}

fn typed_handler() {
    panic!("application callback panic");
}

impl Application for Actions {
    fn build(&self, _: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mode = self.mode.get();
        if mode == "removed" {
            return ui! { Text("Removed") };
        }
        let step = self.step.get();
        let hits = self.hits.clone();
        let view = ctx.with_component("save", |ctx| {
            ui!(ctx; Column {
                Button("Save") {
                    enabled: mode != "disabled",
                    on_click: move || { hits.fetch_add(step, Ordering::SeqCst); }
                }
                Button("Panic") { callback: typed_handler }
            })
        });
        match mode {
            "duplicate" => ctx.with_component("save", |_| view),
            "collision" => Column::new()
                .child(view)
                .child(Button::new("Explicit").id(ButtonId(0xfffe_0000_0000_0000)))
                .build(),
            "modal" => kairux::widgets::overlay_host(
                view,
                &ctx.viewport(),
                vec![kairux::widgets::OverlayView::new(
                    kairux::widgets::OverlayKind::Dialog,
                    Text::new("Modal").build(),
                )],
                ButtonId(39),
            ),
            _ => view,
        }
    }

    fn on_click(&mut self, _: ButtonId) {
        panic!("stale callback fell through to application");
    }
}

#[test]
fn replacement_rollback_disabled_modal_and_cleanup() {
    let mut rt = runtime(Actions::default());
    let original = node(&rt, "Save");
    rt.application().step.set(4);
    rt.rebuild().unwrap();
    assert_eq!(node(&rt, "Save").button_id, original.button_id);
    rt.application().step.set(9);
    for mode in ["duplicate", "collision"] {
        rt.application().mode.set(mode);
        assert!(rt.rebuild().is_err());
    }
    rt.application().mode.set("");
    click(&mut rt, "Save");
    assert_eq!(rt.application().hits.load(Ordering::SeqCst), 4);
    for mode in ["disabled", "modal"] {
        rt.application().mode.set(mode);
        rt.rebuild().unwrap();
        assert!(!rt.perform_semantics_action(original.id, SemanticsAction::Activate));
    }
    rt.application().mode.set("removed");
    rt.rebuild().unwrap();
    assert_eq!(Arc::strong_count(&rt.application().hits), 1);
    assert_eq!(rt.application().hits.load(Ordering::SeqCst), 4);
}

#[test]
fn typed_callback_panics_propagate_without_detaching_the_binding() {
    let mut rt = runtime(Actions::default());
    for _ in 0..2 {
        let panic =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| click(&mut rt, "Panic")))
                .unwrap_err();
        assert_eq!(
            panic.downcast_ref::<&str>(),
            Some(&"application callback panic")
        );
    }
}

#[derive(Default)]
struct Rollback {
    pass: Cell<usize>,
    dirty: Cell<usize>,
}

impl Application for Rollback {
    fn build(&self, _: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _: &MaterialTheme, ctx: &mut BuildContext) -> View {
        self.dirty.set(ctx.dirty_signal_count());
        let pass = self.pass.get();
        self.pass.set(pass + 1);
        if pass == 1 || pass == 2 {
            let key = WidgetKey::root("temporary");
            ctx.state(&key, || 5u32);
            if pass == 2 {
                ctx.state(&key, || 6u32);
            }
            return Text::new("Uncommitted").build();
        }
        ctx.register_focus(&WidgetKey::root("focus"), true, None);
        let count = ctx.signal(&WidgetKey::root("count"), || 0u32);
        ui!(ctx; Button("Increment") { on_click: move || count.update(|n| *n += 1) })
    }
}

#[test]
fn failed_focus_correction_keeps_claims_dirty_snapshot_and_live_handler() {
    let mut rt = runtime(Rollback::default());
    let key = WidgetKey::root("count");
    let signal = rt.widget_state::<Signal<u32>>(&key).unwrap().clone();
    signal.set(11);
    signal.set(12);
    rt.request_focus(&WidgetKey::root("focus")).unwrap();
    assert!(rt.rebuild().is_err());
    assert!(
        rt.widget_state::<u32>(&WidgetKey::root("temporary"))
            .is_none()
    );
    assert_eq!(rt.widget_state::<Signal<u32>>(&key).unwrap().get(), 12);
    click(&mut rt, "Increment");
    assert_eq!(signal.get(), 13);
    assert_eq!(rt.application().dirty.get(), 1);
}

struct ServiceApp;
struct Client(usize);

impl Application for ServiceApp {
    fn services(&self, registry: &mut kairux::ServiceRegistry) {
        registry.provide(Arc::new(Client(42)));
    }
    fn build(&self, _: &MaterialTheme) -> View {
        Column::new().build()
    }
    fn build_with_context(&self, _: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let client = ctx.service::<Client>().unwrap();
        let result = ctx.signal(&WidgetKey::root("result"), || kairux::AsyncValue::Idle);
        let tasks = ctx.tasks();
        let label = format!("{:?}", ctx.observe(&result));
        ui!(ctx; Button(label) {
            on_click: move || {
                let client = client.clone();
                tasks.spawn_into(&result, move |_| Ok(client.0));
            }
        })
    }
}

#[test]
fn application_service_publishes_from_worker_through_the_runtime() {
    let mut rt = runtime(ServiceApp);
    click(&mut rt, "Idle");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !rt
        .semantics_tree()
        .iter()
        .any(|n| n.label.as_deref() == Some("Success(42)"))
    {
        assert!(
            std::time::Instant::now() < deadline,
            "worker did not publish"
        );
        std::thread::yield_now();
        rt.flush().unwrap();
    }
}
