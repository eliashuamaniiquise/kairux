//! Fase 8.1: builders declarativos sobre el `View` existente.
//!
//! La propiedad central que se verifica aquí es la equivalencia:
//! una escena construida con builders produce píxeles idénticos
//! a la misma escena construida con las funciones funcionales
//! anteriores, en densidades 1, 2 y 2.75.

use std::time::{Duration, Instant};

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, PointerButton, Runtime};
use kairux::widgets::{Container, Text, Widget};
use kairux::{
    ButtonId, Color, Column, Container as ContainerWidget, FontStyle, FontWeight, FontWidth,
    Frame, Row, ScrollId, State, TextStyle, Transition, VerticalScroll, View, button, column,
    row, text, typography, vertical_scroll,
};

const CLEAR: Color = Color(0, 0, 0);
const PANEL: Color = Color(10, 20, 30);
const INK: Color = Color(255, 255, 255);
const ACCENT: Color = Color(30, 70, 120);
const ACTION: ButtonId = ButtonId(7);
const SCROLLED: ButtonId = ButtonId(8);
const FOOTER: ButtonId = ButtonId(9);

/// Componente personalizado de usuario: solo implementa `Widget`.
struct Badge {
    label: String,
}

impl Widget for Badge {
    fn build(self) -> View {
        Container::new()
            .child(Text::new(self.label).color(INK))
            .padding(2)
            .background(ACCENT)
            .build()
    }
}

fn functional_badge(label: &str) -> View {
    column([text(label, INK)]).stretch().padding(2).background(ACCENT)
}

fn functional_scene() -> View {
    column([
        typography(
            "Hola",
            TextStyle::new(20.0).weight(FontWeight::Bold),
            INK,
        ),
        button(ACTION, text("Ir", INK)),
        row([text("A", INK), text("B", INK)]).gap(2),
        functional_badge("Nuevo"),
    ])
    .gap(6)
    .padding(3)
    .background(PANEL)
}

fn builder_scene() -> View {
    Column::new()
        .spacing(6)
        .padding(3)
        .background(PANEL)
        .child(
            Text::new("Hola")
                .color(INK)
                .size(20.0)
                .weight(FontWeight::Bold),
        )
        .child(kairux::Button::new("Ir").id(ACTION).text_color(INK))
        .child(
            Row::new()
                .gap(2)
                .child(Text::new("A").color(INK))
                .child(text("B", INK)), // un View ya construido también es Widget
        )
        .child(Badge {
            label: "Nuevo".to_string(),
        })
        .build()
}

fn render_pixels(root: &View, logical: (usize, usize), density: f32) -> Vec<Color> {
    let mut frame = Frame::new(logical.0, logical.1, CLEAR).unwrap();
    frame
        .resize_with_density_f32(logical.0, logical.1, density)
        .unwrap();
    frame.render(root).unwrap();
    frame.pixels().to_vec()
}

#[test]
fn builder_scene_matches_functional_scene_at_all_densities() {
    for density in [1.0f32, 2.0, 2.75] {
        let functional = render_pixels(&functional_scene(), (90, 70), density);
        let declarative = render_pixels(&builder_scene(), (90, 70), density);
        assert_eq!(
            functional, declarative,
            "escenas equivalentes deben coincidir a densidad {density}"
        );
    }
}

#[test]
fn text_setters_match_explicit_text_style() {
    let functional = typography(
        "Aa",
        TextStyle::new(32.0)
            .weight(FontWeight::Bold)
            .style(FontStyle::Italic)
            .width(FontWidth::Condensed)
            .letter_spacing(1.5)
            .line_height(1.2),
        INK,
    );
    let declarative = Text::new("Aa")
        .color(INK)
        .size(32.0)
        .weight(FontWeight::Bold)
        .font_style(FontStyle::Italic)
        .font_width(FontWidth::Condensed)
        .letter_spacing(1.5)
        .line_height(1.2)
        .build();
    assert_eq!(
        render_pixels(&functional, (80, 50), 2.0),
        render_pixels(&declarative, (80, 50), 2.0)
    );
}

#[test]
fn children_collection_and_nesting() {
    let from_collection = Column::new()
        .children((0..3).map(|i| Text::new(format!("L{i}")).color(INK)))
        .build();
    let functional =
        column([text("L0", INK), text("L1", INK), text("L2", INK)]);
    assert_eq!(
        render_pixels(&from_collection, (40, 60), 1.0),
        render_pixels(&functional, (40, 60), 1.0)
    );

    // Anidamiento: columna dentro de contenedor dentro de fila.
    let nested = Row::new()
        .child(
            ContainerWidget::new()
                .child(Column::new().child(Text::new("X").color(INK)))
                .background(PANEL)
                .padding(2),
        )
        .build();
    let functional_nested =
        row([column([column([text("X", INK)])]).stretch().padding(2).background(PANEL)]);
    assert_eq!(
        render_pixels(&nested, (40, 30), 1.0),
        render_pixels(&functional_nested, (40, 30), 1.0)
    );
}

#[test]
fn background_and_gradient_last_setter_wins_in_either_order() {
    let red = Color(200, 0, 0);
    let blue = Color(0, 0, 200);
    let solid_last = ContainerWidget::new()
        .child(Text::new("A").color(INK))
        .gradient(red, blue)
        .background(red)
        .build();
    let functional_solid = column([text("A", INK)])
        .stretch()
        .gradient(red, blue)
        .background(red);
    assert_eq!(
        render_pixels(&solid_last, (30, 24), 1.0),
        render_pixels(&functional_solid, (30, 24), 1.0)
    );

    let gradient_last = ContainerWidget::new()
        .child(Text::new("A").color(INK))
        .background(red)
        .gradient(red, blue)
        .build();
    let functional_gradient = column([text("A", INK)])
        .stretch()
        .background(red)
        .gradient(red, blue);
    assert_eq!(
        render_pixels(&gradient_last, (30, 24), 1.0),
        render_pixels(&functional_gradient, (30, 24), 1.0)
    );
}

#[test]
fn button_builder_identity_and_clicks_like_functional_button() {
    let root = Column::new()
        .child(kairux::Button::new("Ir").id(ACTION).text_color(INK))
        .build();
    let mut frame = Frame::new(30, 30, CLEAR).unwrap();
    frame.render(&root).unwrap();

    // Barrido determinista: algún punto del botón debe completar el click.
    let mut clicked = None;
    'outer: for y in 0..30 {
        for x in 0..30 {
            frame.pointer_down(x, y);
            if let Some(id) = frame.pointer_up(x, y) {
                clicked = Some((id, x, y));
                break 'outer;
            }
        }
    }
    let (id, x, y) = clicked.expect("el botón debe recibir un click en algún punto");
    assert_eq!(id, ACTION);
    // Liberar en otro punto no completa el click (misma semántica que button()).
    frame.pointer_down(x, y);
    assert_eq!(frame.pointer_up(0, 29), None);
}

#[test]
fn button_without_id_never_clicks() {
    let root = Column::new()
        .child(kairux::Button::new("Sin id").text_color(INK))
        .build();
    let mut frame = Frame::new(40, 30, CLEAR).unwrap();
    frame.render(&root).unwrap();
    for y in 0..30 {
        for x in 0..40 {
            frame.pointer_down(x, y);
            assert_eq!(frame.pointer_up(x, y), None, "sin id asignado no hay click");
        }
    }
}

#[test]
fn button_label_style_changes_rendering() {
    let plain = render_pixels(
        &kairux::Button::new("Ir").id(ACTION).text_color(INK).build(),
        (40, 30),
        1.0,
    );
    let styled = render_pixels(
        &kairux::Button::new("Ir")
            .id(ACTION)
            .text_color(INK)
            .text_style(TextStyle::new(24.0))
            .build(),
        (40, 30),
        1.0,
    );
    assert_ne!(plain, styled, "text_style debe alcanzar al motor tipográfico");
}

#[test]
fn vertical_scroll_builder_clips_scrolls_and_preserves_offset() {
    fn functional() -> View {
        column([
            text("A", INK),
            vertical_scroll(
                ScrollId(1),
                column([
                    text("B", INK),
                    text("C", INK),
                    button(SCROLLED, text("D", INK)).padding(0).background(ACCENT),
                ]),
            )
            .flex(1),
            button(FOOTER, text("E", INK)).padding(0),
        ])
    }
    fn declarative() -> View {
        Column::new()
            .child(Text::new("A").color(INK))
            .child(
                VerticalScroll::new(ScrollId(1))
                    .flex(1)
                    .child(
                        Column::new()
                            .child(Text::new("B").color(INK))
                            .child(Text::new("C").color(INK))
                            .child(
                                kairux::Button::new("D")
                                    .id(SCROLLED)
                                    .text_color(INK)
                                    .padding(0)
                                    .background(ACCENT),
                            ),
                    ),
            )
            .child(
                kairux::Button::new("E")
                    .id(FOOTER)
                    .text_color(INK)
                    .padding(0),
            )
            .build()
    }

    for density in [1.0f32, 2.75] {
        let mut functional_frame = Frame::new(24, 60, CLEAR).unwrap();
        functional_frame
            .resize_with_density_f32(24, 60, density)
            .unwrap();
        let mut builder_frame = Frame::new(24, 60, CLEAR).unwrap();
        builder_frame
            .resize_with_density_f32(24, 60, density)
            .unwrap();
        let functional_root = functional();
        let builder_root = declarative();
        functional_frame.render(&functional_root).unwrap();
        builder_frame.render(&builder_root).unwrap();
        assert_eq!(
            functional_frame.pixels(),
            builder_frame.pixels(),
            "antes de desplazar (densidad {density})"
        );

        // Mismos gestos de scroll sobre el viewport en ambas escenas
        // (dos desplazamientos con render intermedio, como el test de
        // composición existente: el segundo lleva el botón D a y≈30).
        for step in 0..2 {
            assert_eq!(
                functional_frame.scroll_vertical(4, 30, 20),
                builder_frame.scroll_vertical(4, 30, 20),
                "scroll {step} (densidad {density})"
            );
            functional_frame.render(&functional_root).unwrap();
            builder_frame.render(&builder_root).unwrap();
            assert_eq!(
                functional_frame.pixels(),
                builder_frame.pixels(),
                "tras desplazar {step} (densidad {density})"
            );
        }

        // El botón desplazado recibe el click en ambas construcciones.
        for frame in [&mut functional_frame, &mut builder_frame] {
            frame.pointer_down(4, 30);
            assert_eq!(frame.pointer_up(4, 30), Some(SCROLLED));
        }
    }
}

// --- Integración con Runtime, State y Transition (demostración) ---

const INCREMENT: ButtonId = ButtonId(1);

struct DeclarativeDemoApp {
    count: State<u32>,
    transition: Transition,
}

impl Application for DeclarativeDemoApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        Column::new()
            .spacing(6)
            .child(
                Text::new(format!("Clics: {}", self.count.get()))
                    .style(theme.typography.body)
                    .color(theme.colors.on_surface),
            )
            .child(
                kairux::Button::new("Incrementar")
                    .id(INCREMENT)
                    .child(theme.styled_text(
                        "Incrementar",
                        theme.typography.label,
                        theme.colors.on_primary_container,
                    ))
                    .background(theme.colors.primary_container)
                    .pressed_overlay(theme.colors.on_primary_container, 46)
                    .rounded(12)
                    .padding(14)
                    .stretch(),
            )
            .child(VerticalScroll::new(ScrollId(1)).child(
                Column::new().child(Text::new("Zona").color(theme.colors.on_surface)),
            ))
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == INCREMENT {
            self.count.update(|value| value + 1);
            self.transition.retarget(u16::MAX, 1000);
        }
    }

    fn tick(&mut self, elapsed: Duration) -> kairux::runtime::TickOutcome {
        let before = self.transition.value();
        let millis = u32::try_from(elapsed.as_millis()).unwrap_or(u32::MAX);
        let active = self.transition.advance(millis);
        let value = self.transition.value();
        kairux::runtime::TickOutcome::new(value != before, active && value != u16::MAX)
    }
}

#[test]
fn declarative_demo_clicks_updates_state_and_animates() {
    let config: AppConfig = "width = 160\nheight = 90\ntheme = light\nfont = roboto"
        .parse()
        .unwrap();
    let mut runtime = Runtime::new(
        config,
        DeclarativeDemoApp {
            count: State::new(0),
            transition: Transition::new(0),
        },
    )
    .unwrap();

    // El botón ocupa la zona baja de la escena (misma geometría que la
    // versión funcional con filled_tonal_button).
    let down = runtime
        .dispatch(Event::PointerDown {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: 20,
            y: 35,
        })
        .unwrap();
    assert!(down.render_needed);
    assert_eq!(runtime.pressed_button(), Some(INCREMENT));

    let up = runtime
        .dispatch(Event::PointerUp {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: 20,
            y: 35,
        })
        .unwrap();
    assert!(up.rebuilt, "un click aceptado reconstruye la raíz");
    assert_eq!(*runtime.application().count.get(), 1);

    // La animación de revelado avanza con ticks del scheduler hasta el final.
    let mut now = Instant::now();
    for _ in 0..12 {
        now += Duration::from_millis(200);
        runtime.tick(now).unwrap();
        if runtime.application().transition.value() == u16::MAX {
            break;
        }
    }
    assert_eq!(runtime.application().transition.value(), u16::MAX);

    // Pausar y reanudar conserva el estado de la aplicación declarativa.
    runtime.pause().unwrap();
    runtime.resume().unwrap();
    assert_eq!(*runtime.application().count.get(), 1);
}

#[test]
fn widget_trait_accepts_views_and_custom_components() {
    // View suelto, builder y componente personalizado en los mismos hijos.
    let root = Column::new()
        .child(text("Funcional", INK))
        .child(Text::new("Declarativo").color(INK))
        .child(Badge {
            label: "Custom".to_string(),
        })
        .children(vec![text("Colección", INK)])
        .build();
    let pixels = render_pixels(&root, (70, 80), 1.0);
    assert!(
        pixels.contains(&ACCENT),
        "el componente personalizado debe pintar su fondo"
    );
    assert!(
        pixels.contains(&INK),
        "los textos deben pintar"
    );
}
