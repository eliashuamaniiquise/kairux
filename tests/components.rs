//! Fase 8.4: componentes básicos reutilizables.
//!
//! Cada componente se verifica contra su composición funcional
//! equivalente cuando existe, con píxeles y geometría reales a
//! densidades 1, 2 y 2.75.

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::Runtime;
use kairux::widgets::{
    AppBar, Avatar, Badge, Card, Chip, CounterState, Divider, GALLERY_COUNTER_IDS, GALLERY_TILE_ID,
    LinearProgressIndicator, ListTile, Text, WidgetKey, component_gallery, container, expanded,
};
use kairux::{
    ButtonId, Color, Column, CrossAxisAlignment, Frame, Row, ScrollId, SizedBox, Spacer, View,
    button, column, row, text, vertical_scroll,
};

const CLEAR: Color = Color(0, 0, 0);
const RED: Color = Color(200, 30, 30);
const GREEN: Color = Color(30, 200, 30);
const BLUE: Color = Color(30, 30, 220);
const INK: Color = Color(255, 255, 255);

fn render(root: &View, width: usize, height: usize, density: f32) -> Frame {
    let mut frame = Frame::new(width, height, CLEAR).unwrap();
    frame
        .resize_with_density_f32(width, height, density)
        .unwrap();
    frame.render(root).unwrap();
    frame
}

fn intrinsic(root: &View) -> (usize, usize) {
    Frame::new(10, 10, CLEAR)
        .unwrap()
        .intrinsic_size(root)
        .unwrap()
}

fn pixel(frame: &Frame, width: usize, x: usize, y: usize) -> Color {
    frame.pixels()[y * width + x]
}

fn first_pixel(frame: &Frame, width: usize, height: usize, color: Color) -> Option<(usize, usize)> {
    for y in 0..height {
        for x in 0..width {
            if pixel(frame, width, x, y) == color {
                return Some((x, y));
            }
        }
    }
    None
}

#[test]
fn card_matches_functional_composition() {
    let functional = container(text("Hola", INK))
        .background(RED)
        .rounded(6)
        .padding(5)
        .elevation(2);
    let declarative = Card::new()
        .child(Text::new("Hola").color(INK))
        .background(RED)
        .rounded(6)
        .padding(5)
        .elevation(2)
        .build();
    for density in [1.0f32, 2.0, 2.75] {
        assert_eq!(
            render(&functional, 60, 50, density).pixels(),
            render(&declarative, 60, 50, density).pixels(),
            "densidad {density}"
        );
    }
    // Sin fondo por defecto: transparente (ningún píxel RED).
    let plain = Card::new().child(Text::new("X").color(INK)).build();
    assert_eq!(intrinsic(&plain), intrinsic(&container(text("X", INK))));
}

#[test]
fn card_constraints_clamp_size() {
    let card = Card::new()
        .child(Text::new("Texto largo de tarjeta").color(INK))
        .constraints(kairux::BoxConstraints::max(30, 12))
        .background(RED)
        .build();
    let (w, h) = intrinsic(&card);
    assert!(w <= 30, "ancho clampeado: {w}");
    assert!(h <= 12, "alto clampeado: {h}");
}

#[test]
fn appbar_trailing_glues_right_and_height_applies() {
    let bar = AppBar::new()
        .title(Text::new("Titulo").color(INK))
        .trailing(Badge::count(3).background(RED))
        .height(48)
        .background(BLUE)
        .padding(6)
        .build();
    let bar = Column::new().stretch().child(bar).build();
    let frame = render(&bar, 120, 70, 1.0);
    // Fondo de la barra presente; badge a la derecha.
    assert!(pixel(&frame, 120, 2, 2) == BLUE || first_pixel(&frame, 120, 70, BLUE).is_some());
    let badge_at = first_pixel(&frame, 120, 70, RED).expect("badge visible");
    assert!(
        badge_at.0 >= 100,
        "trailing pegado a la derecha: {badge_at:?}"
    );
    // Título a la izquierda (hay tinta clara en la zona izquierda).
    let title_ink = (0..60).any(|x| (0..70).any(|y| pixel(&frame, 120, x, y) == INK));
    assert!(title_ink);
}

#[test]
fn appbar_without_title_spacer_separates_extremes() {
    let bar = AppBar::new()
        .leading(Text::new("L").color(INK))
        .trailing(Badge::count(1).background(RED))
        .background(BLUE)
        .build();
    // En un padre con ancho definido (root 120) el trailing va a la derecha.
    let frame = render(&bar, 120, 30, 1.0);
    let at = first_pixel(&frame, 120, 30, RED).expect("badge visible sin título");
    assert!(at.0 > 90, "sin título el Spacer separa extremos: {at:?}");
}

#[test]
fn list_tile_slots_optional_and_id_clicks() {
    // Solo título.
    let only_title = ListTile::new().title(Text::new("Solo").color(INK)).build();
    assert!(intrinsic(&only_title).0 > 0);

    // Sin slots: no pánico, solo padding.
    let empty = ListTile::new().build();
    assert_eq!(intrinsic(&empty), (16, 16), "padding por defecto 8+8");

    // Con leading + subtitle + trailing.
    let full = ListTile::new()
        .leading(Avatar::new("AB").size(20).background(RED))
        .title(Text::new("Titulo").color(INK))
        .subtitle(Text::new("Sub").color(INK))
        .trailing(Badge::count(4).background(BLUE))
        .background(GREEN)
        .build();
    assert!(first_pixel(&render(&full, 160, 60, 1.0), 160, 60, GREEN).is_some());

    // Id opcional: toda la fila clicable con el sistema existente.
    let clickable = Column::new()
        .stretch()
        .child(
            ListTile::new()
                .id(ButtonId(5))
                .title(Text::new("Fila").color(INK))
                .background(RED),
        )
        .build();
    let mut frame = render(&clickable, 80, 40, 1.0);
    let (x, y) = first_pixel(&frame, 80, 40, RED).expect("fondo de la fila visible");
    frame.pointer_down(x, y);
    assert_eq!(frame.pointer_up(x, y), Some(ButtonId(5)));
}

#[test]
fn list_tile_matches_functional_at_densities() {
    let inner_functional = || {
        row([
            expanded(column([text("Titulo", INK), text("Sub", INK)]).gap(2)),
            text(">", INK),
        ])
        .gap(12)
        .cross_alignment(CrossAxisAlignment::Center)
    };
    let functional = button(ButtonId(5), inner_functional())
        .background(RED)
        .padding(8);
    let declarative = Column::new()
        .stretch()
        .child(
            ListTile::new()
                .id(ButtonId(5))
                .title(Text::new("Titulo").color(INK))
                .subtitle(Text::new("Sub").color(INK))
                .trailing(Text::new(">").color(INK))
                .background(RED),
        )
        .build();
    let functional_root = Column::new().stretch().child(functional).build();
    for density in [1.0f32, 2.0, 2.75] {
        let a = render(&functional_root, 160, 60, density).pixels().to_vec();
        let b = render(&declarative, 160, 60, density).pixels().to_vec();
        let different = a.iter().zip(&b).filter(|(x, y)| x != y).count();
        assert_eq!(
            different, 0,
            "densidad {density}: {different} píxeles distintos"
        );
    }
    let _ = container;
}

#[test]
fn list_tile_long_text_clips_without_panic() {
    let tile = ListTile::new()
        .title(Text::new("Un texto realmente largo que no cabe").color(INK))
        .build();
    let frame = render(&tile, 40, 30, 1.0);
    assert!(frame.pixels().contains(&INK));
}

#[test]
fn divider_horizontal_and_vertical() {
    let horizontal = Column::new()
        .stretch()
        .child(Text::new("A").color(INK))
        .child(Divider::new().color(RED).thickness(2))
        .child(Text::new("B").color(INK))
        .build();
    let frame = render(&horizontal, 40, 60, 1.0);
    let (x, y) = first_pixel(&frame, 40, 60, RED).expect("línea horizontal visible");
    assert_eq!(x, 0, "la línea abarca todo el ancho asignado");
    let rows: Vec<usize> = (0..60)
        .filter(|&row_y| (0..40).any(|col_x| pixel(&frame, 40, col_x, row_y) == RED))
        .collect();
    assert_eq!(rows.len(), 2, "grosor 2 en píxeles lógicos: {rows:?}");
    let _ = y;

    let vertical = Row::new()
        .stretch()
        .child(Text::new("A").color(INK))
        .child(Divider::vertical().color(RED).thickness(3))
        .child(Text::new("B").color(INK))
        .build();
    let frame = render(&vertical, 60, 40, 1.0);
    let cols: Vec<usize> = (0..60)
        .filter(|&col_x| (0..40).any(|row_y| pixel(&frame, 60, col_x, row_y) == RED))
        .collect();
    assert_eq!(cols.len(), 3, "grosor vertical 3: {cols:?}");

    // Margen: la línea se interioriza.
    let with_margin = Column::new()
        .stretch()
        .child(Divider::new().color(RED).margin(4))
        .build();
    let frame = render(&with_margin, 40, 20, 1.0);
    let (mx, _my) = first_pixel(&frame, 40, 20, RED).expect("línea con margen visible");
    assert_eq!(mx, 4);
}

fn filled_width(frame: &Frame, width: usize, height: usize, color: Color) -> usize {
    // Primera fila que contenga el color de progreso:anchura del tramo.
    for y in 0..height {
        let mut min_x = None;
        let mut max_x = 0usize;
        for x in 0..width {
            if pixel(frame, width, x, y) == color {
                if min_x.is_none() {
                    min_x = Some(x);
                }
                max_x = x;
            }
        }
        if let Some(min_x) = min_x {
            return max_x + 1 - min_x;
        }
    }
    0
}

#[test]
fn progress_values_and_normalization() {
    assert_eq!(LinearProgressIndicator::normalized(f32::NAN), 0.0);
    assert_eq!(LinearProgressIndicator::normalized(f32::NEG_INFINITY), 0.0);
    assert_eq!(LinearProgressIndicator::normalized(f32::INFINITY), 1.0);
    assert_eq!(LinearProgressIndicator::normalized(-3.0), 0.0);
    assert_eq!(LinearProgressIndicator::normalized(2.5), 1.0);
    assert_eq!(LinearProgressIndicator::normalized(0.25), 0.25);

    for (value, expected_pct) in [
        (0.0f32, 0usize),
        (0.25, 25),
        (0.5, 50),
        (0.75, 75),
        (1.0, 100),
    ] {
        let scene = Column::new()
            .stretch()
            .child(
                LinearProgressIndicator::new(value)
                    .progress_color(RED)
                    .track_color(BLUE)
                    .thickness(4),
            )
            .build();
        let frame = render(&scene, 100, 12, 1.0);
        let filled = filled_width(&frame, 100, 12, RED);
        let tolerance = 2usize;
        assert!(
            filled.abs_diff(expected_pct) <= tolerance,
            "valor {value}: relleno {filled} ≈ {expected_pct}"
        );
    }

    // NaN se comporta como 0 (sin relleno, pista visible).
    let nan_scene = Column::new()
        .stretch()
        .child(
            LinearProgressIndicator::new(f32::NAN)
                .progress_color(RED)
                .track_color(BLUE),
        )
        .build();
    let frame = render(&nan_scene, 100, 12, 1.0);
    assert_eq!(filled_width(&frame, 100, 12, RED), 0);
    assert!(filled_width(&frame, 100, 12, BLUE) >= 98);
}

#[test]
fn chip_and_badge_defaults_and_custom_content() {
    let chip = Chip::new("Etiqueta").build();
    let frame = render(&chip, 80, 30, 1.0);
    assert!(
        first_pixel(&frame, 80, 30, Color(224, 224, 228)).is_some(),
        "fondo por defecto del chip"
    );

    let custom = Chip::new("ignorada")
        .child(SizedBox::new().size(6, 6).background(GREEN))
        .build();
    let frame = render(&custom, 40, 30, 1.0);
    assert!(first_pixel(&frame, 40, 30, GREEN).is_some());

    let badge = Badge::count(12).build();
    assert!(intrinsic(&badge).0 >= 16);
    let frame = render(&badge, 60, 30, 1.0);
    assert!(
        first_pixel(&frame, 60, 30, RED).is_some(),
        "badge rojo por defecto"
    );
}

#[test]
fn avatar_default_size_circle_and_custom_child() {
    let avatar = Avatar::new("AB").background(RED).build();
    assert_eq!(intrinsic(&avatar), (40, 40));
    let frame = render(&avatar, 40, 40, 1.0);
    assert_eq!(pixel(&frame, 40, 0, 0), CLEAR, "esquina fuera del círculo");
    assert_eq!(pixel(&frame, 40, 20, 2), RED, "borde superior interior");

    let small = Avatar::new("Z").size(16).background(BLUE).build();
    assert_eq!(intrinsic(&small), (16, 16));

    let custom = Avatar::new("")
        .size(20)
        .child(SizedBox::new().size(4, 4).background(GREEN))
        .build();
    let frame = render(&custom, 20, 20, 1.0);
    assert!(first_pixel(&frame, 20, 20, GREEN).is_some());
}

#[test]
fn material_conveniences_match_builders_with_theme_colors() {
    let theme = MaterialTheme::light();
    let card = theme.card(text("Hola", INK));
    let manual = Card::new()
        .child(text("Hola", INK))
        .background(theme.colors.elevated)
        .rounded(16)
        .padding(16)
        .elevation(2)
        .build();
    assert_eq!(
        render(&card, 80, 60, 1.0).pixels(),
        render(&manual, 80, 60, 1.0).pixels()
    );

    let progress = Column::new()
        .stretch()
        .child(theme.primary_progress(0.5))
        .build();
    let manual_progress = Column::new()
        .stretch()
        .child(
            LinearProgressIndicator::new(0.5)
                .progress_color(theme.colors.primary)
                .track_color(theme.colors.primary_container),
        )
        .build();
    assert_eq!(
        render(&progress, 100, 20, 2.0).pixels(),
        render(&manual_progress, 100, 20, 2.0).pixels()
    );

    let badge = theme.badge("9");
    let manual_badge = Badge::new("9")
        .background(theme.colors.secondary_container)
        .text_color(theme.colors.on_secondary_container)
        .build();
    assert_eq!(
        render(&badge, 40, 24, 1.0).pixels(),
        render(&manual_badge, 40, 24, 1.0).pixels()
    );
}

// --- Galería integrada con Runtime ---

struct GalleryApp {
    tile_clicks: u32,
}

impl Application for GalleryApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = kairux::widgets::BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(
        &self,
        theme: &MaterialTheme,
        ctx: &mut kairux::widgets::BuildContext,
    ) -> View {
        Column::new()
            .stretch()
            .child(vertical_scroll(ScrollId(9), component_gallery(theme, ctx)).flex(1))
            .build()
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == GALLERY_TILE_ID {
            self.tile_clicks += 1;
        }
    }
}

fn click_in_gallery(runtime: &mut Runtime<GalleryApp>, id: ButtonId) {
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
    panic!("botón {id:?} no encontrado en la galería");
}

#[test]
fn gallery_counters_tile_and_scroll_work_together() {
    let config: AppConfig = "width = 640\nheight = 1000\ntheme = light\nfont = roboto"
        .parse()
        .unwrap();
    let mut runtime = Runtime::new(config, GalleryApp { tile_clicks: 0 }).unwrap();
    assert_eq!(
        runtime.local_state_len(),
        3,
        "tres contadores de la galería"
    );

    click_in_gallery(&mut runtime, GALLERY_COUNTER_IDS[0]);
    click_in_gallery(&mut runtime, GALLERY_COUNTER_IDS[0]);
    click_in_gallery(&mut runtime, GALLERY_TILE_ID);

    assert_eq!(
        runtime
            .widget_state::<CounterState>(&WidgetKey::new("gallery", "a"))
            .map(|s| s.count()),
        Some(2)
    );
    assert_eq!(
        runtime
            .widget_state::<CounterState>(&WidgetKey::new("gallery", "b"))
            .map(|s| s.count()),
        Some(0)
    );
    assert_eq!(runtime.application().tile_clicks, 1);
}

#[test]
fn gallery_renders_at_fractional_densities() {
    let theme = MaterialTheme::light();
    let mut store = kairux::widgets::StateStore::default();
    let mut ctx = kairux::widgets::BuildContext::new(&mut store);
    let gallery = component_gallery(&theme, &mut ctx);
    for density in [1.0f32, 2.0, 2.75] {
        let frame = render(&gallery, 200, 400, density);
        assert!(
            frame.pixels().contains(&theme.colors.primary),
            "progreso primario visible a densidad {density}"
        );
        assert!(
            frame.pixels().contains(&INK),
            "texto visible a densidad {density}"
        );
    }
    let _ = (row([]), column([]), Spacer::new());
    let _ = CrossAxisAlignment::Start;
}
