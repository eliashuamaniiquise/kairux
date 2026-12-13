//! Phase 07G gallery screen: pointer interaction (real
//! hover, enter/leave phases, capture), native cursors,
//! keyboard navigation and scoped shortcuts, automatic
//! control states, tooltips, accessible roles/labels, an
//! inspectable semantics tree, accessible actions (the
//! same controls respond to clicks here; semantics
//! actions themselves are exercised by the test suite
//! through `Runtime::perform_semantics_action`) and
//! reduced motion. Buttons 1400..=1499 belong to here.

use super::GalleryApp;
use super::{responsive_row, section, wrapped_text};
use crate::material::MaterialTheme;
use crate::runtime::{CursorKind, KeyChord, KeyCode, KeyModifiers};
use crate::widgets::{
    AnimatedContainer, AnimationSpec, BuildContext, Button, Checkbox, Column, Container, Focusable,
    PointerPhase, Slider, Switch, Text, TextField, Tooltip, Widget, WidgetKey,
};
use crate::{ButtonId, Color, Frame, View};

const DEMO_KEY: &str = "gallery-a11y";

struct A11yDemoState {
    activations: u32,
    shortcuts: u32,
    last_phase: String,
    reduced: bool,
    color_alt: bool,
}

impl A11yDemoState {
    fn new() -> Self {
        Self {
            activations: 0,
            shortcuts: 0,
            last_phase: "—".to_string(),
            reduced: false,
            color_alt: false,
        }
    }
}

fn demo_key() -> WidgetKey {
    WidgetKey::new(DEMO_KEY, "demo")
}

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let _ = app;
    ctx.set_theme(theme.clone());
    let key = demo_key();
    ctx.set_cursor(ButtonId(1401), CursorKind::Crosshair);

    let (activations, shortcuts, last_phase, reduced, color_alt) = {
        let state = ctx.state::<A11yDemoState>(&key, A11yDemoState::new);
        (
            state.activations,
            state.shortcuts,
            state.last_phase.clone(),
            state.reduced,
            state.color_alt,
        )
    };

    ctx.bind_button(ButtonId(1400), key.clone(), |state: &mut A11yDemoState| {
        state.activations += 1;
        true
    });
    ctx.bind_button(ButtonId(1406), key.clone(), |state: &mut A11yDemoState| {
        state.reduced = !state.reduced;
        true
    });
    ctx.bind_button(ButtonId(1407), key.clone(), |state: &mut A11yDemoState| {
        state.color_alt = !state.color_alt;
        true
    });
    ctx.bind_pointer(
        ButtonId(1403),
        key.clone(),
        |state: &mut A11yDemoState, sample| {
            let label = match sample.phase {
                PointerPhase::Enter => "enter",
                PointerPhase::Leave => "leave",
                PointerPhase::Down => "down",
                PointerPhase::Move => "move",
                PointerPhase::Up => "up",
                PointerPhase::Cancel => "cancel",
            };
            if state.last_phase == label {
                false
            } else {
                state.last_phase = label.to_string();
                true
            }
        },
    );
    ctx.bind_key(
        KeyChord {
            code: KeyCode::Char('s'),
            modifiers: KeyModifiers {
                control: true,
                ..KeyModifiers::default()
            },
        },
        key.clone(),
        |state: &mut A11yDemoState| {
            state.shortcuts += 1;
            true
        },
    );
    ctx.bind_key(
        KeyChord::character('x'),
        key.clone(),
        |state: &mut A11yDemoState| {
            state.shortcuts += 1;
            true
        },
    );

    let button = |id: u64, label: &str| Button::new(label).id(ButtonId(id)).build();
    let hovered = ctx.is_hovered(ButtonId(1400));
    let pressed = ctx.is_pressed(ButtonId(1400));
    let focused = ctx.is_button_focused(ButtonId(1400));
    let age_ms = ctx.hover_age().as_millis();

    let focus_button = Button::new("Boton enfocable")
        .id(ButtonId(1400))
        .themed(theme)
        .build_with_context(ctx);
    let tooltip_view = Tooltip::new(ButtonId(1400), "Tooltip tras 500 ms de hover")
        .child(focus_button)
        .build(ctx);
    let focusable = Focusable::new(WidgetKey::new(DEMO_KEY, "focus1"))
        .button_id(ButtonId(1400))
        .child(tooltip_view)
        .build(ctx);

    let demo_theme = if reduced {
        let mut themed = theme.clone();
        themed.tokens.motion.reduced_motion = true;
        themed
    } else {
        theme.clone()
    };

    // Semantics inspector: render a small sample subtree
    // into a scratch frame and list the collected nodes.
    let inspector_lines = {
        let sample = Column::new()
            .spacing(6)
            .child(Text::new("Inspector de semantica").heading())
            .child(Button::new("Boton de ejemplo").id(ButtonId(1490)))
            .child_ctx(
                ctx,
                Checkbox::new(WidgetKey::new(DEMO_KEY, "sample-check"), ButtonId(1491))
                    .label("Casilla de ejemplo")
                    .initial(true),
            )
            .child(Text::new("Texto plano de ejemplo"))
            .build();
        let mut frame = Frame::new(360, 300, theme.colors.surface).unwrap();
        frame.render(&sample).unwrap();
        frame
            .semantics_nodes()
            .iter()
            .map(|node| {
                format!(
                    "{:?} · {} · acciones:{}",
                    node.role,
                    node.label.as_deref().unwrap_or("—"),
                    node.actions.0
                )
            })
            .collect::<Vec<_>>()
    };

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Hover, foco y activación automática",
            format!(
                "hovered: {hovered} · pressed: {pressed} · focused: {focused} · hover {age_ms} ms · activaciones: {activations}. Tab/Shift+Tab recorren el foco; Enter/Espacio activan el control enfocado."
            ),
            Column::new()
                .spacing(8)
                .child(focusable)
                .child(
                    responsive_row(
                        ctx,
                        vec![
                            Button::new("Cursor cruz: deja el puntero encima")
                                .id(ButtonId(1401))
                                .build_with_context(ctx),
                            button(1407, "Cambiar color motor"),
                        ],
                    ),
                ),
        ))
        .child(section(
            theme,
            "Fases de puntero (enter/leave/down/move/up)",
            format!("Última fase registrada: {last_phase}. Solo mouse/stylus generan hover; el tactil nunca inventa hover."),
            Button::new("Zona de puntero")
                .id(ButtonId(1403))
                .build(),
        ))
        .child(section(
            theme,
            "Teclado: slider con flechas y atajos con ámbito",
            format!(
                "Atajos ejecutados: {shortcuts}. Ctrl+S siempre; la x suelta solo funciona si el campo de texto no tiene el foco (los caracteres del campo nunca se interceptan)."
            ),
            Column::new()
                .spacing(8)
                .child_ctx(
                    ctx,
                    Slider::new(WidgetKey::new(DEMO_KEY, "slider"), ButtonId(1402))
                        .range(0.0, 100.0)
                        .initial(50.0)
                        .step(5.0)
                        .semantics_label("Volumen"),
                )
                .child(wrapped_text(theme, "Con el slider enfocado: flechas ajustan, Home/End van a min/max.")),
        ))
        .child(section(
            theme,
            "Campo de texto (los atajos no roban caracteres)",
            "Escribe aqui: la x suelta debe llegar al texto mientras este campo tenga el foco.",
            Column::new().child_ctx(
                ctx,
                TextField::new(WidgetKey::new(DEMO_KEY, "field"), ButtonId(1410))
                    .initial("Hola")
                    .themed()
                    .semantics_label("Campo de texto"),
            ),
        ))
        .child(section(
            theme,
            "Roles accesibles (casilla y switch)",
            "Ambos registran foco (Tab), se activan con Enter/Espacio y exponen checked en su nodo semantico.",
            Column::new()
                .spacing(8)
                .child_ctx(
                    ctx,
                    Checkbox::new(WidgetKey::new(DEMO_KEY, "check"), ButtonId(1404))
                        .label("Acepto los terminos")
                        .themed(),
                )
                .child_ctx(
                    ctx,
                    Switch::new(WidgetKey::new(DEMO_KEY, "switch"), ButtonId(1405))
                        .label("Modo oscuro")
                        .themed(),
                ),
        ))
        .child(section(
            theme,
            "Árbol semántico inspeccionable",
            "Nodos recolectados al componer una muestra: rol · etiqueta · máscara de acciones.",
            Column::new()
                .spacing(2)
                .children(
                    inspector_lines
                        .into_iter()
                        .map(|line| wrapped_text(theme, line).build())
                        .collect::<Vec<_>>(),
                ),
        ))
        .child(section(
            theme,
            "Reduced motion",
            format!(
                "Activado: {reduced}. Con el activado, la caja de abajo alcanza su color final al instante (sin transición decorativa)."
            ),
            Column::new()
                .spacing(8)
                .child(button(1406, "Alternar reduced motion"))
                .child_ctx(
                    ctx,
                    AnimatedContainer::new(WidgetKey::new(DEMO_KEY, "motion-box"))
                        .spec(AnimationSpec::medium(&demo_theme))
                        .background(if color_alt {
                            Color(230, 90, 70)
                        } else {
                            Color(70, 130, 230)
                        })
                        .padding(12)
                        .rounded(10)
                        .child(wrapped_text(theme, "Caja animada (o instantanea)")),
                ),
        ))
        .child(
            Container::new()
                .child(wrapped_text(
                    theme,
                    "Los cursores son del sistema (nunca dibujados): X11 los aplica de forma nativa; en Android solo hay cursor con mouse/stylus.",
                ))
                .padding(8)
                .build(),
        )
        .build()
}
