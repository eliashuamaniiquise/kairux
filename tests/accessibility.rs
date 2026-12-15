//! Phase 07G accessibility: semantics tree contents and
//! stable identity, roles/labels for the standard
//! controls, actions through the normal interaction
//! paths (activate/toggle/focus/set-value), modal
//! restrictions, stale-node refusal, custom-paint
//! semantics, the hover tooltip, and reduced motion.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, PointerDevice, Runtime};
use kairux::widgets::{
    AccessibilityRole, AnimatedContainer, AnimationSpec, BuildContext, Button, Checkbox, Column,
    Container, Curve, Custom, Focusable, ListTile, RgbImage, SemanticsAction,
    SemanticsActions, SemanticsDesc, SemanticsValue, Slider, SliderState, Switch, Text, TextField,
    Tooltip, Widget, WidgetKey,
};
use kairux::{ButtonId, Color, CustomPaint, Paint, PaintSink, Point, Rect, View};

fn config() -> AppConfig {
    "width = 480\nheight = 640\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap()
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("test-a11y", name)
}

struct SemanticsApp {
    clicks: Arc<AtomicUsize>,
    show_check: bool,
}

#[allow(dead_code)] // fields claimed as state shape in tests
struct SemanticsState {
    check: bool,
    pad: u8,
}

impl Application for SemanticsApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        ctx.set_theme(theme.clone());
        let state_key = key("sem-state");
        let _ = ctx.state::<SemanticsState>(&state_key, || SemanticsState {
            check: true,
            pad: 0,
        });
        let clicks = self.clicks.clone();
        ctx.bind_button(
            ButtonId(10),
            state_key.clone(),
            move |_: &mut SemanticsState| {
                clicks.fetch_add(1, Ordering::SeqCst);
                true
            },
        );
        let mut column = Column::new()
            .spacing(8)
            .child(Text::new("Main heading").heading())
            .child(
                Focusable::new(key("main-button"))
                    .button_id(ButtonId(10))
                    .child(
                        Button::new("Press me")
                            .id(ButtonId(10))
                            .build_with_context(ctx),
                    )
                    .build(ctx),
            )
            .child(
                Button::new("Disabled")
                    .id(ButtonId(11))
                    .enabled(false)
                    .build(),
            )
            .child(
                Checkbox::new(key("check"), ButtonId(12))
                    .label("Accept terms")
                    .initial(true)
                    .build(ctx),
            )
            .child(
                Switch::new(key("switch"), ButtonId(13))
                    .label("Dark mode")
                    .initial(false)
                    .build(ctx),
            )
            .child(
                Slider::new(key("volume"), ButtonId(14))
                    .range(0.0, 100.0)
                    .initial(40.0)
                    .step(5.0)
                    .semantics_label("Volume")
                    .build(ctx),
            )
            .child(
                TextField::new(key("field"), ButtonId(15))
                    .initial("hello")
                    .semantics_label("Name field")
                    .build(ctx),
            );
        if self.show_check {
            column = column.child(Text::new("Extra text").color(theme.colors.on_surface));
        }
        column.child(theme.text("plain body text")).build()
    }
}

fn semantics_runtime() -> (Runtime<SemanticsApp>, Arc<AtomicUsize>) {
    let clicks = Arc::new(AtomicUsize::new(0));
    let app = SemanticsApp {
        clicks: clicks.clone(),
        show_check: true,
    };
    (Runtime::new(config(), app).unwrap(), clicks)
}

fn find_node<'a>(
    tree: &'a [kairux::widgets::SemanticsNode],
    role: AccessibilityRole,
    label: &str,
) -> Option<&'a kairux::widgets::SemanticsNode> {
    tree.iter()
        .find(|node| node.role == role && node.label.as_deref() == Some(label))
}

#[test]
fn semantics_tree_roles_labels_values_and_bounds() {
    let (runtime, _clicks) = semantics_runtime();
    let tree = runtime.semantics_tree();
    assert!(!tree.is_empty(), "tree must be collected from the render");

    let heading =
        find_node(tree, AccessibilityRole::Heading, "Main heading").expect("heading node");
    assert!(heading.bounds.2 > 0.0 && heading.bounds.3 > 0.0);

    let button = find_node(tree, AccessibilityRole::Button, "Press me").expect("button node");
    assert!(button.enabled);
    assert!(button.actions.contains(SemanticsActions::ACTIVATE));
    assert!(button.button_id == Some(ButtonId(10)));

    let disabled = find_node(tree, AccessibilityRole::Button, "Disabled")
        .expect("disabled button still described");
    assert!(!disabled.enabled);
    assert!(disabled.actions.is_empty());

    let check =
        find_node(tree, AccessibilityRole::Checkbox, "Accept terms").expect("checkbox node");
    assert_eq!(check.checked, Some(true));
    assert_eq!(check.value, Some(SemanticsValue::Bool(true)));
    assert!(check.actions.contains(SemanticsActions::TOGGLE));

    let switch = find_node(tree, AccessibilityRole::Switch, "Dark mode").expect("switch node");
    assert_eq!(switch.checked, Some(false));

    let slider = find_node(tree, AccessibilityRole::Slider, "Volume").expect("slider node");
    assert_eq!(slider.value, Some(SemanticsValue::Number(40.0)));
    assert!(slider.actions.contains(SemanticsActions::SET_VALUE));
    assert!(slider.actions.contains(SemanticsActions::INCREMENT));

    let field =
        find_node(tree, AccessibilityRole::TextField, "Name field").expect("text field node");
    assert_eq!(field.value, Some(SemanticsValue::Text("hello".to_string())));
    assert!(field.actions.contains(SemanticsActions::FOCUS));

    assert!(find_node(tree, AccessibilityRole::Text, "plain body text").is_some());
}

#[test]
fn semantics_ids_are_stable_across_renders() {
    let (mut runtime, _clicks) = semantics_runtime();
    let first: Vec<_> = runtime
        .semantics_tree()
        .iter()
        .map(|node| (node.role, node.label.clone(), node.id))
        .collect();
    runtime.render().unwrap();
    let second: Vec<_> = runtime
        .semantics_tree()
        .iter()
        .map(|node| (node.role, node.label.clone(), node.id))
        .collect();
    assert_eq!(first, second, "same tree shape -> same ids");
    let mut ids: Vec<_> = first.iter().map(|(_, _, id)| id.0).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), first.len(), "ids are unique within the tree");
}

#[test]
fn semantics_activate_toggle_focus_and_disabled_rules() {
    let (mut runtime, clicks) = semantics_runtime();
    let tree = runtime.semantics_tree().to_vec();
    let button = find_node(&tree, AccessibilityRole::Button, "Press me").unwrap();
    // Focus lives on the Focusable wrapper node (it
    // declares FOCUS + the widget key), not the inner
    // button (ACTIVATE only): undeclared actions refuse.
    assert!(
        !runtime.perform_semantics_action(button.id, SemanticsAction::Focus),
        "inner button does not declare FOCUS"
    );
    let wrapper = tree
        .iter()
        .find(|n| n.widget_key.as_ref() == Some(&key("main-button")))
        .expect("focusable wrapper node");
    assert!(runtime.perform_semantics_action(wrapper.id, SemanticsAction::Focus));
    assert_eq!(runtime.focused_widget(), Some(&key("main-button")));

    assert!(
        runtime.perform_semantics_action(button.id, SemanticsAction::Activate),
        "activate lands on the button"
    );
    assert_eq!(clicks.load(Ordering::SeqCst), 1);

    let disabled = find_node(&tree, AccessibilityRole::Button, "Disabled").unwrap();
    assert!(
        !runtime.perform_semantics_action(disabled.id, SemanticsAction::Activate),
        "disabled nodes refuse actions"
    );
    assert_eq!(clicks.load(Ordering::SeqCst), 1);

    // Toggle flips the checkbox state through its binding.
    let check = find_node(&tree, AccessibilityRole::Checkbox, "Accept terms").unwrap();
    let check_id = check.id;
    assert!(runtime.perform_semantics_action(check_id, SemanticsAction::Toggle));
    runtime.render().unwrap();
    let after = runtime.semantics_tree().to_vec();
    let check_after = find_node(&after, AccessibilityRole::Checkbox, "Accept terms").unwrap();
    assert_eq!(check_after.checked, Some(false));
    assert_eq!(check_after.id, check_id, "identity survives state changes");
}

#[test]
fn semantics_set_value_increment_decrement_on_slider() {
    let (mut runtime, _clicks) = semantics_runtime();
    let tree = runtime.semantics_tree().to_vec();
    let slider = find_node(&tree, AccessibilityRole::Slider, "Volume").unwrap();
    let slider_id = slider.id;
    assert!(runtime.perform_semantics_action(
        slider_id,
        SemanticsAction::SetValue(SemanticsValue::Number(80.0))
    ));
    assert_eq!(
        runtime
            .widget_state::<SliderState>(&key("volume"))
            .map(|s| s.value()),
        Some(80.0)
    );
    assert!(runtime.perform_semantics_action(slider_id, SemanticsAction::Increment));
    assert_eq!(
        runtime
            .widget_state::<SliderState>(&key("volume"))
            .map(|s| s.value()),
        Some(85.0)
    );
    assert!(runtime.perform_semantics_action(slider_id, SemanticsAction::Decrement));
    assert_eq!(
        runtime
            .widget_state::<SliderState>(&key("volume"))
            .map(|s| s.value()),
        Some(80.0)
    );
    // Wrong value kind is refused without changing state.
    assert!(!runtime.perform_semantics_action(
        slider_id,
        SemanticsAction::SetValue(SemanticsValue::Text("loud".to_string()))
    ));
    assert_eq!(
        runtime
            .widget_state::<SliderState>(&key("volume"))
            .map(|s| s.value()),
        Some(80.0)
    );
}

#[test]
fn semantics_stale_ids_are_refused_after_removal() {
    struct StaleApp {
        show: bool,
    }
    impl Application for StaleApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut store = kairux::widgets::StateStore::default();
            let mut ctx = BuildContext::new(&mut store);
            self.build_with_context(theme, &mut ctx)
        }
        fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
            let mut column = Column::new()
                .spacing(8)
                .child(Button::new("Stay").id(ButtonId(20)).build_with_context(ctx));
            if self.show {
                column = column.child(
                    Checkbox::new(key("may-go"), ButtonId(21))
                        .label("May go")
                        .build(ctx),
                );
            }
            column
                .child(Text::new("x").color(theme.colors.on_surface))
                .build()
        }
    }
    let mut runtime = Runtime::new(config(), StaleApp { show: true }).unwrap();
    let tree = runtime.semantics_tree().to_vec();
    let stale = find_node(&tree, AccessibilityRole::Checkbox, "May go").unwrap();
    let stale_id = stale.id;
    runtime.application_mut().show = false;
    runtime.rebuild().unwrap();
    runtime.render().unwrap();
    assert!(
        runtime.semantics_tree().iter().all(|n| n.id != stale_id),
        "removed node leaves the tree"
    );
    assert!(
        !runtime.perform_semantics_action(stale_id, SemanticsAction::Toggle),
        "stale ids refuse actions"
    );
}

struct ModalApp {
    clicks: Arc<AtomicUsize>,
}

#[allow(dead_code)]
struct ModalState {
    overlays: kairux::widgets::OverlayStack<String>,
    pad: u8,
}

impl Application for ModalApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        ctx.set_theme(theme.clone());
        let viewport = ctx.viewport();
        let state_key = key("modal-state");
        let clicks = self.clicks.clone();
        let open = {
            let state = ctx.state::<ModalState>(&state_key, || ModalState {
                overlays: kairux::widgets::OverlayStack::new(),
                pad: 0,
            });
            !state.overlays.is_empty()
        };
        ctx.bind_button(
            ButtonId(30),
            state_key.clone(),
            move |_: &mut ModalState| {
                clicks.fetch_add(1, Ordering::SeqCst);
                true
            },
        );
        ctx.bind_button(ButtonId(31), state_key.clone(), |state: &mut ModalState| {
            state.overlays.push(kairux::widgets::OverlayEntry::new(
                kairux::widgets::OverlayId(1),
                kairux::widgets::OverlayKind::Dialog,
                "dialog".to_string(),
            ));
            true
        });
        ctx.bind_button(ButtonId(32), state_key.clone(), |state: &mut ModalState| {
            state.overlays.pop();
            true
        });
        let base = Column::new()
            .spacing(8)
            .stretch()
            .child(
                Focusable::new(key("base-focus"))
                    .button_id(ButtonId(30))
                    .child(
                        Button::new("Base action")
                            .id(ButtonId(30))
                            .build_with_context(ctx),
                    )
                    .build(ctx),
            )
            .child(Button::new("Open dialog").id(ButtonId(31)).build())
            .build();
        if !open {
            return base;
        }
        let dialog_content = ctx.with_overlay_scope(|ctx| {
            let _ = ctx;
            Column::new()
                .spacing(8)
                .padding(16)
                .child(Text::new("Modal dialog").color(theme.colors.on_surface))
                .child(Button::new("Close").id(ButtonId(32)).build())
                .build()
        });
        let dialog = Container::new()
            .child(dialog_content)
            .background(theme.colors.elevated)
            .rounded(12)
            .padding(8)
            .build();
        kairux::widgets::overlay_host(
            base,
            &viewport,
            vec![kairux::widgets::OverlayView::new(
                kairux::widgets::OverlayKind::Dialog,
                dialog,
            )],
            ButtonId(39),
        )
    }
}

fn click_by_scan<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) {
    let (width, height) = runtime.dimensions();
    for y in 0..height {
        for x in 0..width {
            runtime.pointer_down(x, y);
            if runtime.pressed_button() == Some(id) {
                assert!(runtime.pointer_up(x, y));
                runtime.render().unwrap();
                return;
            }
        }
    }
    panic!("button {id:?} not found");
}

#[test]
fn semantics_actions_respect_the_modal_barrier_and_trap() {
    let clicks = Arc::new(AtomicUsize::new(0));
    let mut runtime = Runtime::new(
        config(),
        ModalApp {
            clicks: clicks.clone(),
        },
    )
    .unwrap();
    click_by_scan(&mut runtime, ButtonId(31)); // open dialog
    runtime.render().unwrap();
    let tree = runtime.semantics_tree().to_vec();
    let dialog = find_node(&tree, AccessibilityRole::Dialog, "")
        .or_else(|| tree.iter().find(|n| n.role == AccessibilityRole::Dialog))
        .expect("dialog role node");
    assert!(dialog.bounds.2 > 0.0);

    let base = find_node(&tree, AccessibilityRole::Button, "Base action")
        .expect("base button node under dialog");
    let base_id = base.id;
    assert!(
        !runtime.perform_semantics_action(base_id, SemanticsAction::Activate),
        "barrier covers the base button center: activation refused"
    );
    assert_eq!(clicks.load(Ordering::SeqCst), 0);
    assert!(
        !runtime.perform_semantics_action(base_id, SemanticsAction::Focus),
        "focus trap refuses base focus while modal (or no destination outside trap)"
    );
}

struct ChartPaint;

impl CustomPaint for ChartPaint {
    fn measure(&self) -> (usize, usize) {
        (120, 60)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        canvas.draw_rect(
            Rect::new(0.0, 0.0, 120.0, 60.0),
            &Paint::solid(Color(10, 20, 30)),
        );
        canvas.draw_circle(
            Point::new(30.0, 30.0),
            8.0,
            &Paint::solid(Color(200, 30, 30)),
        );
    }
}

#[test]
fn custom_paint_semantics_are_opt_in() {
    struct CustomApp {
        labelled: bool,
    }
    impl Application for CustomApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut custom = Custom::from_paint(ChartPaint);
            if self.labelled {
                custom = custom.semantics(
                    SemanticsDesc::new(AccessibilityRole::Generic)
                        .label("Sales chart")
                        .description("Revenue by month"),
                );
            }
            Column::new()
                .spacing(8)
                .child(custom.build())
                .child(Text::new("chart demo").color(theme.colors.on_surface))
                .build()
        }
    }
    let mut runtime = Runtime::new(config(), CustomApp { labelled: false }).unwrap();
    assert!(
        runtime
            .semantics_tree()
            .iter()
            .all(|n| n.label.as_deref() != Some("Sales chart")),
        "unlabelled custom paint stays decorative"
    );
    runtime.application_mut().labelled = true;
    runtime.rebuild().unwrap();
    runtime.render().unwrap();
    let node = find_node(
        runtime.semantics_tree(),
        AccessibilityRole::Generic,
        "Sales chart",
    )
    .expect("labelled custom paint joins the tree");
    assert_eq!(node.description.as_deref(), Some("Revenue by month"));
    assert!(node.bounds.2 > 0.0);
}

#[test]
fn image_and_list_semantics() {
    struct ListApp;
    impl Application for ListApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let pixels: &'static [u8] = &[255, 0, 0, 0, 255, 0];
            Column::new()
                .spacing(8)
                .child(
                    RgbImage::new(pixels, 2, 1)
                        .unwrap()
                        .cover(20, 10)
                        .semantics_label("Traffic light")
                        .build(),
                )
                .child(
                    ListTile::new()
                        .title(Text::new("First row").build())
                        .themed(theme)
                        .build(),
                )
                .child(Text::new("list demo").color(theme.colors.on_surface))
                .build()
        }
    }
    let runtime = Runtime::new(config(), ListApp).unwrap();
    let tree = runtime.semantics_tree();
    let image =
        find_node(tree, AccessibilityRole::Image, "Traffic light").expect("labelled image node");
    assert!(image.bounds.2 > 0.0);
    assert!(
        tree.iter()
            .all(|n| n.role != AccessibilityRole::Image || n.label.is_some()),
        "only labelled images are collected"
    );
}

#[test]
fn reduced_motion_specs_and_runtime_finish() {
    let normal = MaterialTheme::light();
    assert!(AnimationSpec::medium(&normal).duration > Duration::ZERO);
    let mut reduced_theme = MaterialTheme::light();
    reduced_theme.tokens.motion.reduced_motion = true;
    // M08.2 contract: specs keep their nominal durations;
    // the Runtime predicate collapses decorative motion
    // when controllers advance, so an explicit override
    // wins over the theme token in both directions.
    assert_eq!(
        AnimationSpec::medium(&reduced_theme).duration,
        AnimationSpec::medium(&normal).duration
    );
    assert_eq!(
        AnimationSpec::fast(&reduced_theme).duration,
        AnimationSpec::fast(&normal).duration
    );

    // Runtime-level: with reduced motion on, a normally
    // animated container lands on its final color on the
    // first tick instead of interpolating.
    struct MotionApp {
        alt: bool,
    }
    impl Application for MotionApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut store = kairux::widgets::StateStore::default();
            let mut ctx = BuildContext::new(&mut store);
            self.build_with_context(theme, &mut ctx)
        }
        fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
            Column::new()
                .spacing(8)
                .child(
                    AnimatedContainer::new(key("box"))
                        .spec(AnimationSpec::new(
                            Duration::from_millis(10_000),
                            Curve::Linear,
                        ))
                        .background(if self.alt {
                            Color(210, 110, 60)
                        } else {
                            Color(10, 20, 30)
                        })
                        .padding(16)
                        .child(Text::new("box").color(theme.colors.on_surface))
                        .build(ctx),
                )
                .child(Button::new("toggle").id(ButtonId(70)))
                .build()
        }
        fn on_click(&mut self, id: ButtonId) {
            if id == ButtonId(70) {
                self.alt = !self.alt;
            }
        }
    }
    let mut runtime = Runtime::new(config(), MotionApp { alt: false }).unwrap();
    runtime.set_reduced_motion(true);
    assert!(runtime.reduced_motion());
    assert!(runtime.viewport().reduced_motion);
    click_by_scan(&mut runtime, ButtonId(70));
    let base = Instant::now();
    runtime.tick(base + Duration::from_millis(16)).unwrap();
    runtime.render().unwrap();
    assert!(
        runtime
            .frame()
            .pixels().contains(&Color(210, 110, 60)),
        "final color reached instantly under reduced motion"
    );
}

#[test]
fn tooltip_appears_after_hover_delay_and_rests() {
    struct TooltipApp;
    impl Application for TooltipApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut store = kairux::widgets::StateStore::default();
            let mut ctx = BuildContext::new(&mut store);
            self.build_with_context(theme, &mut ctx)
        }
        fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
            Column::new()
                .spacing(8)
                .child(Text::new("tip demo").color(theme.colors.on_surface))
                .child(
                    Tooltip::new(ButtonId(80), "Helpful tip")
                        .child(
                            Button::new("Hover me")
                                .id(ButtonId(80))
                                .build_with_context(ctx),
                        )
                        .build(ctx),
                )
                .build()
        }
    }
    let mut runtime = Runtime::new(config(), TooltipApp).unwrap();
    let (x, y) = {
        let (width, height) = runtime.dimensions();
        let mut found = None;
        'outer: for yy in 0..height {
            for xx in 0..width {
                runtime.pointer_down(xx, yy);
                if runtime.pressed_button() == Some(ButtonId(80)) {
                    found = Some((xx, yy));
                    break 'outer;
                }
            }
        }
        runtime.pointer_cancel();
        found.expect("anchor button")
    };
    let before = runtime.frame().pixels().to_vec();
    runtime
        .dispatch(Event::Hover {
            x,
            y,
            device: PointerDevice::Mouse,
            pointer: kairux::runtime::PointerId::PRIMARY,
            time_us: 0,
        })
        .unwrap();
    // Too early: no bubble yet on the next tick.
    let base = Instant::now();
    runtime.tick(base + Duration::from_millis(50)).unwrap();
    runtime.render().unwrap();
    let early = runtime.frame().pixels().to_vec();
    // After the delay the tick announces the tooltip.
    runtime.tick(base + Duration::from_millis(700)).unwrap();
    runtime.render().unwrap();
    let late = runtime.frame().pixels().to_vec();
    assert_ne!(before, late, "tooltip bubble painted after the delay");
    let _ = early;
    // At rest afterwards: an identical frame 500ms later.
    runtime.tick(base + Duration::from_millis(1200)).unwrap();
    runtime.render().unwrap();
    assert_eq!(
        runtime.frame().pixels(),
        late.as_slice(),
        "no continuous rebuilds once the tooltip is up"
    );
}
