//! Fase 8.3: geometría del sistema de layout avanzado.
//!
//! Todas las reglas trabajan en píxeles lógicos; la densidad se
//! aplica una sola vez en Engine. Las posiciones se comprueban
//! sobre píxeles reales y tamaños intrínsecos, no solo compilando.

use kairux::widgets::{Center, Text, sized_box};
use kairux::{
    Align, BoxConstraints, Button, ButtonId, Column, ConstrainedBox, CrossAxisAlignment,
    Expanded, Frame, HorizontalAlignment, MainAxisAlignment, Padding, Row, ScrollId, SizedBox,
    Spacer, VerticalAlignment, VerticalScroll, View, column, row, text,
    vertical_scroll,
};

const CLEAR: kairux::Color = kairux::Color(0, 0, 0);
const RED: kairux::Color = kairux::Color(200, 30, 30);
const GREEN: kairux::Color = kairux::Color(30, 200, 30);
const BLUE: kairux::Color = kairux::Color(30, 30, 220);
const INK: kairux::Color = kairux::Color(255, 255, 255);

fn render(root: &View, width: usize, height: usize, density: f32) -> Frame {
    let mut frame = Frame::new(width, height, CLEAR).unwrap();
    frame.resize_with_density_f32(width, height, density).unwrap();
    frame.render(root).unwrap();
    frame
}

fn intrinsic(root: &View) -> (usize, usize) {
    Frame::new(10, 10, CLEAR).unwrap().intrinsic_size(root).unwrap()
}

fn pixel(frame: &Frame, width: usize, x: usize, y: usize) -> kairux::Color {
    frame.pixels()[y * width + x]
}

fn colored_box(color: kairux::Color, width: usize, height: usize) -> View {
    SizedBox::new().size(width, height).background(color).build()
}

#[test]
fn box_constraints_normalize_and_clamp() {
    let c = BoxConstraints::new(10, Some(4), 0, None);
    assert_eq!(c.max_width, Some(10), "rango imposible: gana el mínimo");
    assert_eq!(c.clamp_width(3), 10);
    assert_eq!(c.clamp_width(50), 10);
    assert_eq!(c.clamp_height(7), 7);

    let exact = BoxConstraints::exact(12, 8);
    assert!(exact.is_width_exact() && exact.is_height_exact());
    assert_eq!(exact.clamp_width(999), 12);
    assert_eq!(exact.clamp_height(0), 8);

    let max_only = BoxConstraints::max(20, 9);
    assert_eq!(max_only.min_width, 0);
    assert_eq!(max_only.clamp_width(25), 20);
    assert_eq!(max_only.clamp_width(5), 5);

    let free = BoxConstraints::unbounded();
    assert_eq!(free.clamp_width(12345), 12345);
    assert_eq!(free.clamp_height(0), 0);
}

#[test]
fn sized_box_builder_matches_functional_and_measures_exact() {
    let functional = sized_box(Some(20), Some(10), Some(text("A", INK))).background(RED);
    let declarative = SizedBox::new()
        .size(20, 10)
        .child(Text::new("A").color(INK))
        .background(RED)
        .build();
    assert_eq!(intrinsic(&declarative), (20, 10));
    assert_eq!(
        render(&functional, 40, 30, 1.0).pixels(),
        render(&declarative, 40, 30, 1.0).pixels()
    );
    // Eje sin fijar = tamaño del hijo.
    let partial = SizedBox::new().width(33).child(Text::new("A").color(INK)).build();
    assert_eq!(partial_size(&partial).0, 33);
}

fn partial_size(view: &View) -> (usize, usize) {
    intrinsic(view)
}

#[test]
fn constrained_box_clamps_to_min_and_max() {
    let capped = ConstrainedBox::new(BoxConstraints::max(10, 8))
        .child(Text::new("XXXXXXXXXX").color(INK))
        .build();
    assert_eq!(intrinsic(&capped), (10, 8));

    let floored = ConstrainedBox::new(BoxConstraints::new(50, None, 30, None))
        .child(Text::new("A").color(INK))
        .build();
    assert_eq!(intrinsic(&floored), (50, 30));

    let exact = ConstrainedBox::new(BoxConstraints::exact(14, 6))
        .child(Text::new("A").color(INK))
        .build();
    assert_eq!(intrinsic(&exact), (14, 6));
}

#[test]
fn main_alignment_column_positions() {
    let three = |alignment: MainAxisAlignment| {
        Column::new()
            .main_alignment(alignment)
            .child(colored_box(RED, 6, 4))
            .child(colored_box(GREEN, 6, 4))
            .child(colored_box(BLUE, 6, 4))
            .build()
    };
    // Frame 20x40; contenido 12 de alto; libre = 28.
    let start = render(&three(MainAxisAlignment::Start), 20, 40, 1.0);
    assert_eq!(pixel(&start, 20, 0, 0), RED);
    assert_eq!(pixel(&start, 20, 0, 39), CLEAR);

    let center = render(&three(MainAxisAlignment::Center), 20, 40, 1.0);
    assert_eq!(pixel(&center, 20, 0, 13), CLEAR);
    assert_eq!(pixel(&center, 20, 0, 14), RED);
    assert_eq!(pixel(&center, 20, 0, 25), BLUE);
    assert_eq!(pixel(&center, 20, 0, 26), CLEAR);

    let end = render(&three(MainAxisAlignment::End), 20, 40, 1.0);
    assert_eq!(pixel(&end, 20, 0, 27), CLEAR);
    assert_eq!(pixel(&end, 20, 0, 28), RED);
    assert_eq!(pixel(&end, 20, 0, 39), BLUE);
}

fn row_of_three(alignment: MainAxisAlignment) -> View {
    Row::new()
        .main_alignment(alignment)
        .child(colored_box(RED, 6, 4))
        .child(colored_box(GREEN, 6, 4))
        .child(colored_box(BLUE, 6, 4))
        .build()
}

#[test]
fn main_alignment_row_distributions() {
    // Frame 30 de ancho; hijos 6+6+6; libre = 12.
    let between = render(&row_of_three(MainAxisAlignment::SpaceBetween), 30, 10, 1.0);
    assert_eq!(pixel(&between, 30, 0, 0), RED);
    assert_eq!(pixel(&between, 30, 11, 0), CLEAR);
    assert_eq!(pixel(&between, 30, 12, 0), GREEN);
    assert_eq!(pixel(&between, 30, 24, 0), BLUE);
    assert_eq!(pixel(&between, 30, 29, 0), BLUE);

    let around = render(&row_of_three(MainAxisAlignment::SpaceAround), 30, 10, 1.0);
    assert_eq!(pixel(&around, 30, 0, 0), CLEAR);
    assert_eq!(pixel(&around, 30, 2, 0), RED);
    assert_eq!(pixel(&around, 30, 12, 0), GREEN);
    assert_eq!(pixel(&around, 30, 22, 0), BLUE);
    assert_eq!(pixel(&around, 30, 28, 0), CLEAR);

    let evenly = render(&row_of_three(MainAxisAlignment::SpaceEvenly), 30, 10, 1.0);
    assert_eq!(pixel(&evenly, 30, 2, 0), CLEAR);
    assert_eq!(pixel(&evenly, 30, 3, 0), RED);
    assert_eq!(pixel(&evenly, 30, 12, 0), GREEN);
    assert_eq!(pixel(&evenly, 30, 21, 0), BLUE);
    assert_eq!(pixel(&evenly, 30, 27, 0), CLEAR);
}

#[test]
fn main_alignment_edge_cases_odd_single_and_empty() {
    // Libre impar (31 - 18 = 13): Center deja 6 delante y 7 detrás.
    let center = render(&row_of_three(MainAxisAlignment::Center), 31, 10, 1.0);
    assert_eq!(pixel(&center, 31, 5, 0), CLEAR);
    assert_eq!(pixel(&center, 31, 6, 0), RED);

    // SpaceBetween con un hijo = Start.
    let single = Row::new()
        .main_alignment(MainAxisAlignment::SpaceBetween)
        .child(colored_box(RED, 6, 4))
        .build();
    let frame = render(&single, 30, 10, 1.0);
    assert_eq!(pixel(&frame, 30, 0, 0), RED);
    assert_eq!(pixel(&frame, 30, 6, 0), CLEAR);

    // SpaceAround con un hijo = Center.
    let single_around = Row::new()
        .main_alignment(MainAxisAlignment::SpaceAround)
        .child(colored_box(RED, 6, 4))
        .build();
    let frame = render(&single_around, 30, 10, 1.0);
    assert_eq!(pixel(&frame, 30, 12, 0), RED);

    // Sin hijos: no pánico, tamaño cero.
    let empty = Column::new()
        .main_alignment(MainAxisAlignment::SpaceEvenly)
        .build();
    assert_eq!(intrinsic(&empty), (0, 0));
    let _ = render(&empty, 10, 10, 1.0);
}

#[test]
fn cross_alignment_positions_and_stretch() {
    let scene = |alignment: CrossAxisAlignment| {
        Column::new()
            .cross_alignment(alignment)
            .child(colored_box(RED, 6, 4))
            .build()
    };
    let center = render(&scene(CrossAxisAlignment::Center), 30, 10, 1.0);
    assert_eq!(pixel(&center, 30, 11, 0), CLEAR);
    assert_eq!(pixel(&center, 30, 12, 0), RED);
    assert_eq!(pixel(&center, 30, 17, 0), RED);
    assert_eq!(pixel(&center, 30, 18, 0), CLEAR);

    let end = render(&scene(CrossAxisAlignment::End), 30, 10, 1.0);
    assert_eq!(pixel(&end, 30, 23, 0), CLEAR);
    assert_eq!(pixel(&end, 30, 24, 0), RED);
    assert_eq!(pixel(&end, 30, 29, 0), RED);

    let stretch = render(&scene(CrossAxisAlignment::Stretch), 30, 10, 1.0);
    assert_eq!(pixel(&stretch, 30, 0, 0), RED);
    assert_eq!(pixel(&stretch, 30, 29, 0), RED);

    // stretch() histórico y CrossAxisAlignment::Stretch coinciden.
    let legacy = Column::new()
        .stretch()
        .child(colored_box(RED, 6, 4))
        .build();
    assert_eq!(stretch.pixels(), render(&legacy, 30, 10, 1.0).pixels());
}

#[test]
fn flex_distribution_is_deterministic_without_gaps() {
    // Ancho 31: fijo 5 + flex 1 + flex 1 => 5 + 13 + 13 (residuo al último).
    let scene = Row::new()
        .child(colored_box(BLUE, 5, 4))
        .child(Expanded::new(colored_box(RED, 0, 4)))
        .child(Expanded::new(colored_box(GREEN, 0, 4)))
        .build();
    let frame = render(&scene, 31, 10, 1.0);
    assert_eq!(pixel(&frame, 31, 4, 0), BLUE);
    assert_eq!(pixel(&frame, 31, 5, 0), RED);
    assert_eq!(pixel(&frame, 31, 17, 0), RED);
    assert_eq!(pixel(&frame, 31, 18, 0), GREEN);
    assert_eq!(pixel(&frame, 31, 30, 0), GREEN);

    // Pesos 1:2 sobre 30: 10 y 20 (secuencial sin pérdidas).
    let weighted = Row::new()
        .child(Expanded::new(colored_box(RED, 0, 4)))
        .child(Expanded::new(colored_box(GREEN, 0, 4)).flex(2))
        .build();
    let frame = render(&weighted, 30, 10, 1.0);
    assert_eq!(pixel(&frame, 30, 9, 0), RED);
    assert_eq!(pixel(&frame, 30, 10, 0), GREEN);
    assert_eq!(pixel(&frame, 30, 29, 0), GREEN);
}

#[test]
fn spacer_pushes_siblings_apart() {
    let row_scene = Row::new()
        .child(colored_box(RED, 6, 4))
        .child(Spacer::new())
        .child(colored_box(BLUE, 6, 4))
        .build();
    let frame = render(&row_scene, 30, 10, 1.0);
    assert_eq!(pixel(&frame, 30, 0, 0), RED);
    assert_eq!(pixel(&frame, 30, 23, 0), CLEAR);
    assert_eq!(pixel(&frame, 30, 24, 0), BLUE);

    let column_scene = Column::new()
        .child(colored_box(RED, 6, 4))
        .child(Spacer::new())
        .child(colored_box(BLUE, 6, 4))
        .build();
    let frame = render(&column_scene, 20, 30, 1.0);
    assert_eq!(pixel(&frame, 20, 0, 25), CLEAR);
    assert_eq!(pixel(&frame, 20, 0, 26), BLUE);
}

#[test]
fn align_positions_child_within_allocated_space() {
    let scene = Column::new()
        .child(
            SizedBox::new()
                .size(30, 20)
                .child(
                    Align::new(colored_box(RED, 6, 4))
                        .horizontal(HorizontalAlignment::End)
                        .vertical(VerticalAlignment::Center),
                ),
        )
        .build();
    let frame = render(&scene, 40, 30, 1.0);
    assert_eq!(pixel(&frame, 40, 24, 8), RED);
    assert_eq!(pixel(&frame, 40, 29, 11), RED);
    assert_eq!(pixel(&frame, 40, 23, 8), CLEAR);
    assert_eq!(pixel(&frame, 40, 24, 7), CLEAR);

    // Align::center ≡ Center histórico.
    let via_align = Column::new()
        .child(
            SizedBox::new()
                .size(30, 20)
                .child(Align::center(colored_box(RED, 6, 4))),
        )
        .build();
    let via_center = Column::new()
        .child(
            SizedBox::new()
                .size(30, 20)
                .child(Center::new(colored_box(RED, 6, 4))),
        )
        .build();
    assert_eq!(
        render(&via_align, 40, 30, 1.0).pixels(),
        render(&via_center, 40, 30, 1.0).pixels()
    );
}

#[test]
fn padding_widget_matches_functional_padding() {
    let functional =
        column([text("A", INK)]).padding(3).background(RED);
    let declarative = Padding::new(3)
        .child(Text::new("A").color(INK))
        .background(RED)
        .build();
    assert_eq!(
        render(&functional, 30, 30, 1.0).pixels(),
        render(&declarative, 30, 30, 1.0).pixels()
    );
    assert!(intrinsic(&declarative).0 > intrinsic(&text("A", INK)).0);
}

#[test]
fn overflow_packs_at_start_and_clips() {
    // Contenido de 16 en un marco de 10 con Center: libre = 0.
    let scene = Column::new()
        .main_alignment(MainAxisAlignment::Center)
        .child(colored_box(RED, 6, 8))
        .child(colored_box(BLUE, 6, 8))
        .build();
    let frame = render(&scene, 20, 10, 1.0);
    assert_eq!(pixel(&frame, 20, 0, 0), RED);
    assert_eq!(pixel(&frame, 20, 0, 9), BLUE, "el segundo se recorta al marco");
}

#[test]
fn alignment_and_constraints_match_functional_across_densities() {
    fn functional() -> View {
        column([
            row([text("A", INK), sized_box(Some(6), Some(4), None).background(RED)])
                .gap(2)
                .background(BLUE),
            sized_box(Some(10), Some(5), None).background(GREEN),
        ])
        .gap(3)
        .padding(2)
        .background(RED)
    }
    fn declarative() -> View {
        Column::new()
            .gap(3)
            .padding(2)
            .background(RED)
            .child(
                Row::new()
                    .gap(2)
                    .background(BLUE)
                    .child(Text::new("A").color(INK))
                    .child(colored_box(RED, 6, 4)),
            )
            .child(colored_box(GREEN, 10, 5))
            .build()
    }
    for density in [1.0f32, 1.25, 1.5, 2.0, 2.625, 2.75] {
        assert_eq!(
            render(&functional(), 60, 40, density).pixels(),
            render(&declarative(), 60, 40, density).pixels(),
            "densidad {density}"
        );
    }
}

#[test]
fn resize_redistributes_space_between() {
    let scene = row_of_three(MainAxisAlignment::SpaceBetween);
    let mut frame = Frame::new(30, 10, CLEAR).unwrap();
    frame.render(&scene).unwrap();
    assert_eq!(pixel(&frame, 30, 29, 0), BLUE);
    frame.resize(60, 10).unwrap();
    frame.render(&scene).unwrap();
    assert_eq!(pixel(&frame, 60, 59, 0), BLUE);
    assert_eq!(pixel(&frame, 60, 6, 0), CLEAR);
}

#[test]
fn scroll_preserves_offset_across_remove_and_reinsert_same_id() {
    let with_scroll = || {
        Column::new()
            .child(Text::new("A").color(INK))
            .child(
                VerticalScroll::new(ScrollId(1))
                    .flex(1)
                    .child(
                        Column::new()
                            .child(Text::new("B").color(INK))
                            .child(Text::new("C").color(INK))
                            .child(Button::new("D").id(ButtonId(8))),
                    ),
            )
            .child(Button::new("E").id(ButtonId(10)).padding(0))
            .build()
    };
    let mut frame = Frame::new(24, 60, CLEAR).unwrap();
    frame.render(&with_scroll()).unwrap();
    assert!(frame.scroll_vertical(4, 30, 20));
    frame.render(&with_scroll()).unwrap();
    let scrolled = frame.pixels().to_vec();

    // La región desaparece una reconstrucción…
    frame.render(&column([])).unwrap();
    // …y vuelve con el mismo ScrollId: el offset se conserva
    // (Engine lo retiene por id, recortado a max_offset).
    frame.render(&with_scroll()).unwrap();
    assert_eq!(frame.pixels(), scrolled.as_slice());
}

#[test]
fn scroll_with_cross_end_alignment_and_click() {
    let scene = Column::new()
        .cross_alignment(CrossAxisAlignment::End)
        .child(Text::new("A").color(INK))
        .child(
            VerticalScroll::new(ScrollId(2))
                .flex(1)
                .child(
                    Column::new()
                        .cross_alignment(CrossAxisAlignment::End)
                        .child(Text::new("B").color(INK))
                        .child(Text::new("C").color(INK))
                        .child(Text::new("F").color(INK))
                        .child(
                            Button::new("D").id(ButtonId(9)).background(RED).padding(0),
                        ),
                ),
        )
        .build();
    let mut frame = Frame::new(24, 60, CLEAR).unwrap();
    frame.render(&scene).unwrap();
    assert!(frame.scroll_vertical(20, 30, 20));
    frame.render(&scene).unwrap();
    // Buscar el botón por su fondo y clicar ahí (hit-test tras scroll).
    let width = 24usize;
    let mut found = None;
    'scan: for y in 0..60 {
        for x in 0..width {
            if pixel(&frame, width, x, y) == RED {
                found = Some((x, y));
                break 'scan;
            }
        }
    }
    let (x, y) = found.expect("el botón desplazado debe ser visible");
    frame.pointer_down(x, y);
    assert_eq!(frame.pointer_up(x, y), Some(ButtonId(9)));
}

/// Escena adaptable: cabecera con Spacer, columna centrada con
/// restricciones, lista con scroll. El botón de cabecera se pega
/// al borde derecho a cualquier ancho disponible.
fn adaptable_scene() -> View {
    Column::new()
        .stretch()
        .child(
            Row::new()
                .child(Text::new("Titulo").color(INK))
                .child(Spacer::new())
                .child(Button::new("OK").id(ButtonId(1))),
        )
        .child(
            Align::center(
                ConstrainedBox::new(BoxConstraints::max(120, 40))
                    .child(Column::new().child(Text::new("Tarjeta").color(INK))),
            )
            .background(BLUE),
        )
        .child(
            VerticalScroll::new(ScrollId(3))
                .flex(1)
                .child(
                    Column::new()
                        .children((0..12).map(|i| Text::new(format!("Linea {i}")).color(INK))),
                ),
        )
        .build()
}

#[test]
fn adaptable_scene_header_button_follows_width() {
    let button_bg = kairux::Color(90, 224, 190); // fondo por defecto de button()
    for width in [120usize, 240, 400] {
        let frame = render(&adaptable_scene(), width, 120, 1.0);
        let mut max_x = 0usize;
        let mut found = false;
        for y in 0..120 {
            for x in 0..width {
                if pixel(&frame, width, x, y) == button_bg {
                    found = true;
                    max_x = max_x.max(x);
                }
            }
        }
        assert!(found, "botón visible a ancho {width}");
        assert_eq!(
            max_x,
            width - 1,
            "el Spacer pega el botón al borde derecho a ancho {width}"
        );
    }
}

#[test]
fn nested_alignment_inside_scroll_viewport() {
    // Contenido alineado a la derecha dentro de un scroll: las
    // cajas quedan a la derecha del viewport.
    let scene = Column::new()
        .stretch()
        .child(
            VerticalScroll::new(ScrollId(4))
                .flex(1)
                .child(
                    Column::new()
                        .cross_alignment(CrossAxisAlignment::End)
                        .child(colored_box(RED, 6, 4))
                        .child(colored_box(GREEN, 6, 4)),
                ),
        )
        .build();
    let frame = render(&scene, 30, 40, 1.0);
    assert_eq!(pixel(&frame, 30, 29, 1), RED);
    assert_eq!(pixel(&frame, 30, 0, 1), CLEAR);
}

#[test]
fn legacy_stretch_and_flex_layouts_unchanged() {
    // Escena al estilo histórico: flex + stretch sin alineaciones.
    let functional = column([
        text("A", INK),
        vertical_scroll(
            ScrollId(1),
            column([text("B", INK), text("C", INK)]),
        )
        .flex(1),
        text("E", INK),
    ]);
    let declarative = Column::new()
        .child(Text::new("A").color(INK))
        .child(
            VerticalScroll::new(ScrollId(1))
                .flex(1)
                .child(
                    Column::new()
                        .child(Text::new("B").color(INK))
                        .child(Text::new("C").color(INK)),
                ),
        )
        .child(Text::new("E").color(INK))
        .build();
    assert_eq!(
        render(&functional, 24, 60, 1.0).pixels(),
        render(&declarative, 24, 60, 1.0).pixels()
    );
}

// --- Text wrapping (Fase 8.5, Paso 2) ---

fn ink_span(frame: &Frame, width: usize, height: usize, color: kairux::Color) -> Option<(usize, usize, usize, usize)> {
    let mut min_x = usize::MAX;
    let mut min_y = usize::MAX;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    for y in 0..height {
        for x in 0..width {
            if pixel(frame, width, x, y) == color {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x == usize::MAX {
        None
    } else {
        Some((min_x, min_y, max_x, max_y))
    }
}

#[test]
fn wrap_word_breaks_long_text_to_available_width() {
    use kairux::TextWrap;
    let long = "una descripcion bastante larga que no cabe en una sola linea";
    let wrapped = Text::new(long).color(INK).wrap(TextWrap::Word).build();
    let frame = render(&wrapped, 60, 80, 1.0);
    let (min_x, min_y, max_x, max_y) = ink_span(&frame, 60, 80, INK).expect("tinta visible");
    assert!(max_x < 60, "sin desborde por la derecha: x={max_x}");
    assert!(max_y - min_y > 20, "varias líneas: alto {}px", max_y - min_y);
    let _ = min_x;

    // Sin wrapping (defecto histórico): una sola línea recortada al marco.
    let plain = Text::new(long).color(INK).build();
    let frame = render(&plain, 60, 80, 1.0);
    let (_, min_y, max_x, max_y) = ink_span(&frame, 60, 80, INK).expect("tinta visible");
    assert!(max_y - min_y < 20, "una sola línea");
    assert!(max_x >= 45, "llega hasta el borde (recortado): x={max_x}");
}

#[test]
fn wrap_inside_flex_row_child_uses_remaining_width() {
    // Phase 07B regression (Discord MessageItem): a wrapped
    // text inside a flex column next to a fixed avatar must
    // wrap within the width left by the avatar and the gap,
    // not within the full row width.
    use kairux::TextWrap;
    let scene = Row::new()
        .spacing(16)
        .child(colored_box(RED, 40, 40))
        .child(
            Expanded::new(
                Column::new()
                    .spacing(2)
                    .child(Text::new("Autor").color(INK))
                    .child(
                        Text::new(
                            "un mensaje bastante largo que debe envolverse en varias lineas sin salirse",
                        )
                        .color(INK)
                        .wrap(TextWrap::Word),
                    ),
            )
            .flex(1),
        )
        .build();
    let frame = render(&scene, 160, 140, 1.0);
    let (_, min_y, max_x, max_y) = ink_span(&frame, 160, 140, INK).expect("visible ink");
    assert!(max_x < 160, "wrapped text stays inside the row: x={max_x}");
    assert!(
        max_y - min_y > 30,
        "several wrapped lines below the author row: {}px",
        max_y - min_y
    );
}

#[test]
fn wrap_character_breaks_long_words_and_explicit_newlines() {
    use kairux::TextWrap;
    let by_char = Text::new("Supercalifragilisticoespialidoso")
        .color(INK)
        .wrap(TextWrap::Character)
        .build();
    let frame = render(&by_char, 40, 90, 1.0);
    let (_, min_y, max_x, max_y) = ink_span(&frame, 40, 90, INK).expect("tinta");
    assert!(max_x < 40);
    assert!(max_y - min_y > 25, "palabra rota en varias líneas: {}", max_y - min_y);

    let explicit = Text::new("Línea uno\nLínea dos\nLínea tres")
        .color(INK)
        .wrap(TextWrap::Word)
        .build();
    let frame = render(&explicit, 120, 90, 1.0);
    let (_, min_y, _, max_y) = ink_span(&frame, 120, 90, INK).expect("tinta");
    assert!(max_y - min_y > 35, "tres líneas explícitas: {}", max_y - min_y);
}

#[test]
fn wrap_align_center_and_following_sibling_moves_down() {
    use kairux::TextWrap;
    // El hermano tras un texto envuelto se coloca bajo todas las líneas.
    let scene = Column::new()
        .child(
            Text::new("texto largo que ocupa varias lineas en este marco estrecho")
                .color(INK)
                .wrap(TextWrap::Word),
        )
        .child(colored_box(RED, 6, 4))
        .build();
    let frame = render(&scene, 50, 220, 1.0);
    let red_top = (0..220)
        .find(|&y| (0..50).any(|x| pixel(&frame, 50, x, y) == RED))
        .expect("caja roja visible");
    assert!(red_top > 30, "el hermano baja tras el texto envuelto: y={red_top}");

    // Alineación centrada de la segunda línea: la tinta no empieza en x=0 en todas.
    let centered = Text::new("una descripcion bastante larga para envolver")
        .color(INK)
        .wrap(TextWrap::Word)
        .align(kairux::TextAlign::Center)
        .build();
    let frame = render(&centered, 60, 80, 1.0);
    let (min_x, _, _, _) = ink_span(&frame, 60, 80, INK).expect("tinta");
    assert!(min_x <= 2, "la línea más ancha llena el ancho (centrada empieza en ~0): x={min_x}");
}

#[test]
fn wrap_at_fractional_densities_and_accents() {
    use kairux::TextWrap;
    let wrapped = Text::new("Descripción acentuada que debe envolverse en varias líneas")
        .color(INK)
        .wrap(TextWrap::Word)
        .build();
    for density in [1.0f32, 2.0, 2.75] {
        let frame = render(&wrapped, 60, 80, density);
        assert!(
            ink_span(&frame, 60, 80, INK).is_some(),
            "tinta visible a densidad {density}"
        );
    }
}

#[test]
fn scroll_with_aligned_content_keeps_natural_height() {
    // Regression (gallery width audit): content wrapped
    // in a horizontally-centered Align inside a
    // VerticalScroll used to lose its natural height in
    // arrange (aligned boxes take the arranged height),
    // so max_offset collapsed to 0 and scrolling never
    // moved. Scroll must arrange content at its natural
    // height.
    let tall = || {
        VerticalScroll::new(ScrollId(77))
            .flex(1)
            .child(
                Align::new(
                    Column::new()
                        .spacing(0)
                        .children(
                            (0..12)
                                .map(|i| {
                                    colored_box(
                                        if i % 2 == 0 { RED } else { BLUE },
                                        60,
                                        30,
                                    )
                                })
                                .collect::<Vec<_>>(),
                        )
                        .build(),
                )
                .horizontal(HorizontalAlignment::Center)
                .build(),
            )
            .build()
    };
    let mut frame = Frame::new(120, 100, CLEAR).unwrap();
    frame.render(&tall()).unwrap();
    assert!(frame.scroll_vertical(60, 50, 90), "aligned scroll content must scroll");
    assert_eq!(frame.scroll_offset(ScrollId(77)), 90);
    frame.render(&tall()).unwrap();
    // After scrolling 90px, content y 90..120 (band 3,
    // BLUE for odd indices) is visible at the top.
    assert_eq!(pixel(&frame, 120, 60, 2), BLUE);
}
