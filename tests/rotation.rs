//! M07.3.1 rotation regression (Runtime level): a resize
//! sequence portrait <-> landscape at device density must
//! swap the logical viewport, preserve component state,
//! and keep pointer hit-testing aligned with the resized
//! layout. The Android host geometry that feeds these
//! resize events (stale content-rect handling, swapchain
//! recreation) is covered by host unit tests and physical
//! device evidence; this test pins the Runtime contract.

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, Runtime};
use kairux::widgets::{BuildContext, Column, TextField, TextFieldState, WidgetKey};
use kairux::{ButtonId, View};

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("rotation-test", name)
}

struct RotationApp;

impl Application for RotationApp {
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
                TextField::new(key("field"), ButtonId(1))
                    .initial("hola")
                    .semantics_label("Field")
                    .themed()
                    .build(ctx),
            )
            .child(
                TextField::new(key("notes"), ButtonId(2))
                    .initial("ab\ncd")
                    .min_lines(2)
                    .max_lines(4)
                    .semantics_label("Notes")
                    .themed()
                    .build(ctx),
            )
            .build()
    }
}

fn config() -> AppConfig {
    "width = 393\nheight = 784\ntheme = light\nfont = roboto\nbackend = cpu"
        .parse()
        .unwrap()
}

fn resize(rt: &mut Runtime<RotationApp>, width: usize, height: usize) {
    rt.dispatch(Event::Resize {
        width,
        height,
        density: 2.75,
    })
    .unwrap();
    rt.render().unwrap();
}

fn field_node(rt: &Runtime<RotationApp>, label: &str) -> kairux::SemanticsNode {
    rt.semantics_tree()
        .iter()
        .find(|node| node.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing node {label}"))
        .clone()
}

#[test]
fn rotation_swaps_viewport_preserves_state_and_hit_testing() {
    let mut rt = Runtime::new(config(), RotationApp).unwrap();
    resize(&mut rt, 393, 792);
    let portrait = field_node(&rt, "Field");
    assert!(
        portrait.bounds.3 < portrait.bounds.2,
        "portrait field is wider than tall: {:?}",
        portrait.bounds
    );

    // Type into the field so state has content to preserve.
    rt.request_focus(&key("field")).unwrap();
    rt.flush().unwrap();
    rt.dispatch(Event::TextInput("!".to_string())).unwrap();
    rt.flush().unwrap();
    assert_eq!(
        rt.widget_state::<TextFieldState>(&key("field"))
            .expect("field state")
            .controller()
            .text(),
        "hola!"
    );

    // Rotate to landscape: logical viewport swaps, the
    // stretched field follows the new width, text survives.
    resize(&mut rt, 840, 360);
    let landscape = field_node(&rt, "Field");
    assert!(
        landscape.bounds.2 > portrait.bounds.2,
        "landscape field widens: {:?} vs {:?}",
        landscape.bounds,
        portrait.bounds
    );
    assert_eq!(
        rt.widget_state::<TextFieldState>(&key("field"))
            .expect("field state")
            .controller()
            .text(),
        "hola!",
        "text state survives rotation"
    );
    assert_eq!(
        rt.focused_widget(),
        Some(&key("field")),
        "logical focus survives rotation"
    );

    // Pointer hit-testing follows the resized layout: a
    // tap at the center of the landscape field bounds
    // focuses it (focus was already there; move it away
    // first via the notes field, then tap back).
    rt.request_focus(&key("notes")).unwrap();
    rt.flush().unwrap();
    let (x, y, w, h) = landscape.bounds;
    let (cx, cy) = ((x + w / 2.0) as usize, (y + h / 2.0) as usize);
    assert!(rt.pointer_down(cx, cy));
    rt.pointer_up(cx, cy);
    rt.flush().unwrap();
    rt.render().unwrap();
    assert_eq!(
        rt.focused_widget(),
        Some(&key("field")),
        "tap at landscape bounds center hits the field"
    );

    // Back to portrait: bounds narrow again, state intact.
    resize(&mut rt, 393, 792);
    let back = field_node(&rt, "Field");
    assert!(
        back.bounds.2 < landscape.bounds.2,
        "returning to portrait narrows the field: {:?}",
        back.bounds
    );
    assert_eq!(
        rt.widget_state::<TextFieldState>(&key("field"))
            .expect("field state")
            .controller()
            .text(),
        "hola!"
    );
    assert_eq!(
        rt.widget_state::<TextFieldState>(&key("notes"))
            .expect("notes state")
            .controller()
            .text(),
        "ab\ncd"
    );
}
