//! Fase 8.7.3: TextField, geometría tipográfica y eventos de edición.

use std::time::{Duration, Instant};

use kairux::app::{AppConfig, Application};
use kairux::editing::{EditCommand, EditEvent, layout_geometry, scalar_count};
use kairux::gallery::{GalleryApp, GalleryScreen};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, PointerButton, Runtime};
use kairux::typography::FontManager;
use kairux::widgets::{
    BuildContext, Column, SizedBox, Text, TextField, TextFieldState, VerticalScroll, WidgetKey,
};
use kairux::{Button, ButtonId, Color, FontFamily, ScrollId, TextStyle, View};

const CURSOR: Color = Color(30, 100, 220);
const SELECTION_BG: Color = Color(170, 205, 255);

fn count_color<A: Application>(runtime: &Runtime<A>, color: Color) -> usize {
    runtime
        .frame()
        .pixels()
        .iter()
        .filter(|&&p| p == color)
        .count()
}

fn config() -> AppConfig {
    "width = 400\nheight = 400\ntheme = light\nfont = roboto"
        .parse()
        .unwrap()
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("tf", name)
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

fn click_field<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) {
    let (x, y) = find_point(runtime, id);
    runtime.pointer_down(x, y);
    assert!(runtime.pointer_up(x, y));
    runtime.render().unwrap();
}

struct FieldApp {
    initial: String,
    disabled: bool,
    readonly: bool,
}

impl Default for FieldApp {
    fn default() -> Self {
        Self {
            initial: "Hola".to_string(),
            disabled: false,
            readonly: false,
        }
    }
}

impl Application for FieldApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        Column::new()
            .spacing(8)
            .child(
                TextField::new(key("main"), ButtonId(901))
                    .initial(self.initial.clone())
                    .enabled(!self.disabled)
                    .readonly(self.readonly)
                    .build(ctx),
            )
            .child(Button::new("Otro").id(ButtonId(902)))
            .build()
    }
}

fn field_text(runtime: &Runtime<FieldApp>) -> String {
    runtime
        .widget_state::<TextFieldState>(&key("main"))
        .map(|s| s.controller().text().to_string())
        .unwrap_or_default()
}

fn cursor_color_xs<A: Application>(runtime: &Runtime<A>) -> Vec<usize> {
    let (w, h) = runtime.dimensions();
    let pixels = runtime.frame().pixels();
    let mut xs = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if pixels[y * w + x] == CURSOR {
                xs.push(x);
            }
        }
    }
    xs.sort_unstable();
    xs.dedup();
    xs
}

#[test]
fn geometry_cursor_positions_and_hit_roundtrip() {
    let fonts = FontManager::with_builtin_fonts().unwrap();
    let style = TextStyle::default();
    let text = "Wiñ ítems";
    let geometry = layout_geometry(&fonts, &FontFamily::default(), text, &style).unwrap();
    assert!(geometry.width() > 0.0);
    // Roundtrip exacto en todas las fronteras distinguibles.
    for (offset, _) in text.char_indices() {
        let x = geometry.cursor_x(offset);
        assert_eq!(geometry.hit_test(x), offset, "offset {offset} en x={x}");
    }
    assert_eq!(geometry.hit_test(geometry.cursor_x(text.len())), text.len());
    assert_eq!(
        geometry.hit_test(-50.0),
        0,
        "antes del inicio: primer offset"
    );
    assert_eq!(
        geometry.hit_test(10_000.0),
        text.len(),
        "después del final: último offset"
    );

    // Roboto proporcional: 'W' es mucho más ancha que 'i'.
    let wide = layout_geometry(&fonts, &FontFamily::default(), "WWWW", &style).unwrap();
    let narrow = layout_geometry(&fonts, &FontFamily::default(), "iiii", &style).unwrap();
    assert!(
        wide.width() > narrow.width() * 2.0,
        "proporcional real: {} vs {}",
        wide.width(),
        narrow.width()
    );

    // Kerning: el par AV ocupa menos que la suma de avances sueltos.
    let av = layout_geometry(&fonts, &FontFamily::default(), "AV", &style).unwrap();
    let a = layout_geometry(&fonts, &FontFamily::default(), "A", &style).unwrap();
    let v = layout_geometry(&fonts, &FontFamily::default(), "V", &style).unwrap();
    assert!(
        av.width() < a.width() + v.width(),
        "kerning AV: {} < {} + {}",
        av.width(),
        a.width(),
        v.width()
    );

    // Vacío: geometría en cero sin pánico.
    let empty = layout_geometry(&fonts, &FontFamily::default(), "", &style).unwrap();
    assert_eq!(empty.cursor_x(0), 0.0);
    assert_eq!(empty.hit_test(30.0), 0);
}

// --- Integración Runtime + foco + eventos ---

#[test]
fn tap_focuses_and_positions_cursor() {
    let mut runtime = Runtime::new(config(), FieldApp::default()).unwrap();
    assert_eq!(runtime.focused_widget(), None);
    click_field(&mut runtime, ButtonId(901));
    assert_eq!(runtime.focused_widget(), Some(&key("main")));
    assert!(
        !cursor_color_xs(&runtime).is_empty(),
        "el cursor enfocado se pinta"
    );

    // Tap cerca del inicio: el cursor salta a la primera frontera.
    let (fx, fy) = find_point(&mut runtime, ButtonId(901));
    runtime.pointer_down(fx, fy);
    let (_id, rect) = runtime.frame().pressed_area().unwrap();
    runtime.pointer_up(fx, fy);
    runtime.render().unwrap();
    runtime
        .dispatch(Event::PointerDown {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rect.0 + 1,
            y: rect.1 + rect.3 / 2,
        })
        .unwrap();
    runtime
        .dispatch(Event::PointerUp {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rect.0 + 1,
            y: rect.1 + rect.3 / 2,
        })
        .unwrap();
    let cursor = runtime
        .widget_state::<TextFieldState>(&key("main"))
        .map(|s| s.controller().cursor())
        .unwrap();
    assert!(
        cursor <= 2,
        "tap al inicio deja el cursor al principio: {cursor}"
    );
}

#[test]
fn focused_cursor_and_selection_do_not_fill_the_field() {
    // Regresión 8.7.3: paint_surface (radio 0, color sólido)
    // rellenaba todo el clip; el cursor de 1 px inundaba el campo.
    let mut runtime = Runtime::new(config(), FieldApp::default()).unwrap();
    click_field(&mut runtime, ButtonId(901));
    let (fx, fy) = find_point(&mut runtime, ButtonId(901));
    runtime.pointer_down(fx, fy);
    let (_id, rect) = runtime.frame().pressed_area().unwrap();
    runtime.pointer_up(fx, fy);
    runtime.render().unwrap();

    let cursor_pixels = count_color(&runtime, CURSOR);
    assert!(cursor_pixels > 0, "cursor visible con foco");
    assert!(
        cursor_pixels <= rect.3,
        "cursor de ~1 px de ancho ({} px para alto {}), no el campo entero",
        cursor_pixels,
        rect.3
    );
    let (w, _) = runtime.dimensions();
    let right_edge = runtime.frame().pixels()[(rect.1 + rect.3 / 2) * w + rect.0 + rect.2 - 1];
    assert_ne!(right_edge, CURSOR, "fondo intacto en el borde derecho");
    assert_ne!(right_edge, SELECTION_BG);

    // Seleccionar todo: fondo solo bajo el texto y texto visible.
    runtime
        .dispatch(Event::EditCommand(EditCommand::SelectAll))
        .unwrap();
    runtime.render().unwrap();
    let selection_pixels = count_color(&runtime, SELECTION_BG);
    assert!(selection_pixels > 0, "hay selección pintada");
    assert!(
        selection_pixels < rect.2 * rect.3,
        "la selección no cubre todo el campo: {selection_pixels} de {}",
        rect.2 * rect.3
    );
    let dark_pixels = runtime
        .frame()
        .pixels()
        .iter()
        .filter(|p| p.0 < 80 && p.1 < 80 && p.2 < 80)
        .count();
    assert!(
        dark_pixels > 0,
        "el texto se sigue viendo sobre la selección"
    );
}

#[test]
fn text_input_and_commands_route_only_with_focus_and_window() {
    let mut runtime = Runtime::new(config(), FieldApp::default()).unwrap();
    // Sin foco: rechazado sin efecto.
    let outcome = runtime.dispatch(Event::TextInput("á".to_string())).unwrap();
    assert_eq!(outcome, kairux::runtime::EventOutcome::default());
    assert_eq!(field_text(&runtime), "Hola");

    click_field(&mut runtime, ButtonId(901));
    // El tap dejó el cursor al inicio; llevarlo al final para append.
    runtime
        .dispatch(Event::EditCommand(EditCommand::MoveEnd))
        .unwrap();
    runtime
        .dispatch(Event::TextInput("áé".to_string()))
        .unwrap();
    assert_eq!(field_text(&runtime), "Holaáé");
    runtime.render().unwrap();

    // Sin foco de ventana: rechazado.
    runtime.set_window_focused(false);
    runtime.dispatch(Event::TextInput("x".to_string())).unwrap();
    assert_eq!(field_text(&runtime), "Holaáé");
    runtime.set_window_focused(true);

    // Comandos reales.
    runtime
        .dispatch(Event::EditCommand(EditCommand::Backspace))
        .unwrap();
    assert_eq!(field_text(&runtime), "Holaá");
    runtime
        .dispatch(Event::EditCommand(EditCommand::SelectAll))
        .unwrap();
    runtime
        .dispatch(Event::TextInput("Nuevo".to_string()))
        .unwrap();
    assert_eq!(
        field_text(&runtime),
        "Nuevo",
        "insertar sustituye la selección"
    );
    runtime
        .dispatch(Event::EditCommand(EditCommand::MoveStart))
        .unwrap();
    runtime
        .dispatch(Event::EditCommand(EditCommand::Delete))
        .unwrap();
    assert_eq!(field_text(&runtime), "uevo");
    runtime.render().unwrap();
}

#[test]
fn drag_selects_and_does_not_click_other_buttons() {
    let mut runtime = Runtime::new(config(), FieldApp::default()).unwrap();
    click_field(&mut runtime, ButtonId(901));
    let (_id, rect) = {
        let (x, y) = find_point(&mut runtime, ButtonId(901));
        runtime.pointer_down(x, y);
        let area = runtime.frame().pressed_area().unwrap();
        runtime.pointer_up(x, y);
        runtime.render().unwrap();
        area
    };
    let y = rect.1 + rect.3 / 2;
    runtime
        .dispatch(Event::PointerDown {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rect.0 + 2,
            y,
        })
        .unwrap();
    runtime
        .dispatch(Event::PointerMove {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x: rect.0 + rect.2 - 2,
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
            x: rect.0 + rect.2 - 2,
            y,
        })
        .unwrap();
    runtime.render().unwrap();
    let selected = runtime
        .widget_state::<TextFieldState>(&key("main"))
        .map(|s| s.controller().selected_text().to_string())
        .unwrap_or_default();
    assert!(
        selected.len() >= 3,
        "el arrastre selecciona texto: {selected:?}"
    );
    // El otro botón no recibió click durante el arrastre.
    assert_eq!(runtime.pressed_button(), None);
}

#[test]
fn disabled_field_neither_focuses_nor_edits() {
    let mut runtime = Runtime::new(
        config(),
        FieldApp {
            disabled: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(matches!(
        runtime.request_focus(&key("main")),
        Err(kairux::runtime::FocusError::Disabled(_))
    ));
    runtime.dispatch(Event::TextInput("x".to_string())).unwrap();
    assert_eq!(field_text(&runtime), "Hola");
    assert!(cursor_color_xs(&runtime).is_empty(), "sin cursor visible");
}

#[test]
fn readonly_field_focuses_and_selects_but_rejects_mutation() {
    let mut runtime = Runtime::new(
        config(),
        FieldApp {
            readonly: true,
            ..Default::default()
        },
    )
    .unwrap();
    click_field(&mut runtime, ButtonId(901));
    assert_eq!(runtime.focused_widget(), Some(&key("main")));
    runtime.dispatch(Event::TextInput("x".to_string())).unwrap();
    assert_eq!(field_text(&runtime), "Hola", "sin mutación en solo lectura");
    runtime
        .dispatch(Event::EditCommand(EditCommand::Backspace))
        .unwrap();
    assert_eq!(field_text(&runtime), "Hola");
    // Pero mover el cursor sí funciona.
    runtime
        .dispatch(Event::EditCommand(EditCommand::MoveStart))
        .unwrap();
    let cursor = runtime
        .widget_state::<TextFieldState>(&key("main"))
        .map(|s| s.controller().cursor());
    assert_eq!(cursor, Some(0));
}

#[test]
fn horizontal_scroll_keeps_cursor_visible_and_resize_keeps_clipping() {
    struct LongApp;
    impl Application for LongApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut store = kairux::widgets::StateStore::default();
            let mut ctx = BuildContext::new(&mut store);
            self.build_with_context(theme, &mut ctx)
        }
        fn build_with_context(&self, _t: &MaterialTheme, ctx: &mut BuildContext) -> View {
            Column::new()
                .child(
                    SizedBox::new().width(90).child(
                        TextField::new(key("long"), ButtonId(905))
                            .initial("Una frase suficientemente larga para desplazar")
                            .build(ctx),
                    ),
                )
                .build()
        }
    }
    let mut runtime = Runtime::new(config(), LongApp).unwrap();
    click(&mut runtime, ButtonId(905));
    runtime.render().unwrap();
    let xs = cursor_color_xs(&runtime);
    assert!(
        !xs.is_empty(),
        "cursor visible con texto desplazado (cursor al final)"
    );
    assert!(
        xs.iter().all(|&x| x < 90),
        "el cursor queda dentro del campo (90px): {xs:?}"
    );

    // Al inicio de nuevo: el cursor vuelve a la izquierda visible.
    runtime
        .dispatch(Event::EditCommand(EditCommand::MoveStart))
        .unwrap();
    runtime.render().unwrap();
    // cursor_color_xs es para FieldApp; recalcular aquí sobre el frame.
    let (w, h) = runtime.dimensions();
    let pixels = runtime.frame().pixels();
    let mut min_x = usize::MAX;
    for y in 0..h {
        for x in 0..w {
            if pixels[y * w + x] == CURSOR {
                min_x = min_x.min(x);
            }
        }
    }
    assert!(
        min_x < 24,
        "cursor a la izquierda tras MoveStart: x={min_x}"
    );

    // Resize más ancho: sigue sin desbordar (clipping al nuevo viewport).
    runtime.resize(300, 300).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.frame().dimensions(), (300, 300));
}

#[test]
fn suspension_preserves_editor_and_focus() {
    let mut runtime = Runtime::new(config(), FieldApp::default()).unwrap();
    click_field(&mut runtime, ButtonId(901));
    runtime
        .dispatch(Event::EditCommand(EditCommand::MoveEnd))
        .unwrap();
    runtime.dispatch(Event::TextInput("!".to_string())).unwrap();
    runtime.pause().unwrap();
    assert_eq!(field_text(&runtime), "Hola!");
    assert_eq!(runtime.focused_widget(), Some(&key("main")));
    runtime.dispatch(Event::TextInput("x".to_string())).unwrap();
    assert_eq!(field_text(&runtime), "Hola!", "suspendido: sin edición");
    runtime.resume().unwrap();
    runtime.dispatch(Event::TextInput("?".to_string())).unwrap();
    assert_eq!(field_text(&runtime), "Hola!?");
}

#[test]
fn gallery_textfields_are_real_and_independent() {
    let config: AppConfig = "width = 640\nheight = 1100\ntheme = light\nfont = roboto"
        .parse()
        .unwrap();
    let mut runtime = Runtime::new(config, GalleryApp::new()).unwrap();
    click(&mut runtime, GalleryScreen::FocusInput.nav_id());
    // Scroll in small steps until field A (901) enters
    // the viewport (the redesigned page is taller, and
    // large jumps could skip past the field).
    let mut found = false;
    for _ in 0..60 {
        // The field shrink-wraps its text (91px), so scan
        // a coarse grid across the width, not one column.
        let (w, h) = runtime.dimensions();
        'scan: for yy in 0..h {
            for xx in (0..w).step_by(8) {
                runtime.pointer_down(xx, yy);
                if runtime.pressed_button() == Some(ButtonId(901)) {
                    runtime.pointer_cancel();
                    // Comfortably inside the viewport (the
                    // test scrolls back up 110px next).
                    if yy < 800 {
                        found = true;
                        break 'scan;
                    }
                }
            }
        }
        if found {
            break;
        }
        // Scroll from y=200 (below the header): a point
        // lower down can land inside the nested
        // VirtualList viewport, which would swallow the
        // deltas instead of scrolling the page.
        runtime
            .dispatch(Event::Scroll {
                x: 320,
                y: 200,
                delta: 200,
                horizontal_delta: 0,
            })
            .unwrap();
        runtime.render().unwrap();
    }
    assert!(found, "field A (901) should scroll into view");
    let (x, y) = find_point(&mut runtime, ButtonId(901));
    assert!(runtime.scroll_vertical(x, y, -110));
    runtime.render().unwrap();
    // El campo A (901) se enfoca con su tap y acepta la inserción por evento.
    click(&mut runtime, ButtonId(901));
    assert_eq!(runtime.focused_widget().map(|k| k.name()), Some("field-a"));
    // Simula el recorte del viewport por el teclado. El campo completo
    // estaba por debajo del nuevo borde antes de desplazar el scroll.
    let (field_x, field_top) = find_point(&mut runtime, ButtonId(901));
    let field_height = (field_top..runtime.dimensions().1)
        .take_while(|&y| {
            runtime.pointer_down(field_x, y);
            let hit = runtime.pressed_button() == Some(ButtonId(901));
            runtime.pointer_cancel();
            hit
        })
        .count();
    let offset = runtime.frame().scroll_offset(ScrollId(50));
    let height = field_top.checked_sub(20).unwrap();
    let opened = Instant::now();
    runtime.resize(640, height).unwrap();
    runtime.rebuild_for_keyboard(true, opened).unwrap();
    assert_eq!(runtime.frame().scroll_offset(ScrollId(50)), offset);
    let frame = runtime.tick(opened + Duration::from_millis(120)).unwrap();
    assert!(frame.rendered && !frame.rebuilt);
    let intermediate = runtime.frame().scroll_offset(ScrollId(50));
    runtime.tick(opened + Duration::from_millis(250)).unwrap();
    let revealed = runtime.frame().scroll_offset(ScrollId(50));
    assert!(offset < intermediate && intermediate < revealed);
    let (x, y) = find_point(&mut runtime, ButtonId(901));
    assert!(y + field_height <= height);
    runtime.pointer_down(x, y + field_height - 1);
    assert_eq!(runtime.pressed_button(), Some(ButtonId(901)));
    runtime.pointer_cancel();
    runtime.dispatch(Event::TextInput("á".to_string())).unwrap();
    let text_a = runtime
        .widget_state::<TextFieldState>(&WidgetKey::new("focus", "field-a"))
        .map(|s| s.controller().text().to_string())
        .unwrap_or_default();
    assert!(text_a.contains('á'), "editor A de la galería: {text_a}");
    let text_b = runtime
        .widget_state::<TextFieldState>(&WidgetKey::new("focus", "field-b"))
        .map(|s| s.controller().text().to_string())
        .unwrap_or_default();
    assert!(text_b.is_empty(), "editor B intacto: {text_b}");
    let closed = opened + Duration::from_millis(500);
    runtime.resize(640, 1100).unwrap();
    runtime.rebuild_for_keyboard(false, closed).unwrap();
    let from = runtime.frame().scroll_offset(ScrollId(50));
    runtime.tick(closed + Duration::from_millis(120)).unwrap();
    let intermediate = runtime.frame().scroll_offset(ScrollId(50));
    assert!(
        offset < intermediate && intermediate < from,
        "restauración: original={offset}, intermedio={intermediate}, inicio={from}"
    );
    runtime.tick(closed + Duration::from_millis(250)).unwrap();
    assert_eq!(runtime.frame().scroll_offset(ScrollId(50)), offset);
    assert_eq!(
        find_point(&mut runtime, ButtonId(901)),
        (field_x, field_top)
    );
    let _ = EditEvent::Text(String::new());
    let _ = scalar_count("x");
}

#[test]
fn vertical_drag_on_field_inside_scroll_captures_without_scrolling() {
    // Auditoría 8.7.4 §12: un arrastre que nace sobre el campo lo
    // captura el campo (selección por proyección x); la rueda
    // sobre el campo sí desplaza la región exterior (ruta Linux).
    struct ScrollApp;
    impl Application for ScrollApp {
        fn build(&self, theme: &MaterialTheme) -> View {
            let mut store = kairux::widgets::StateStore::default();
            let mut ctx = BuildContext::new(&mut store);
            self.build_with_context(theme, &mut ctx)
        }
        fn build_with_context(&self, _t: &MaterialTheme, ctx: &mut BuildContext) -> View {
            let mut rows = Column::new().spacing(4).child(
                TextField::new(key("scrolled"), ButtonId(910))
                    .initial("Hola, Kairux")
                    .build(ctx),
            );
            for i in 0..30 {
                rows = rows.child(Text::new(format!("Fila {i}")));
            }
            VerticalScroll::new(ScrollId(97))
                .child(rows.build())
                .build()
        }
    }
    let offset_of = |runtime: &Runtime<ScrollApp>| runtime.frame().scroll_offset(ScrollId(97));
    let mut runtime = Runtime::new(config(), ScrollApp).unwrap();
    click(&mut runtime, ButtonId(910));
    assert_eq!(runtime.focused_widget(), Some(&key("scrolled")));
    let (fx, fy) = find_point(&mut runtime, ButtonId(910));
    runtime.pointer_down(fx, fy);
    let (_id, rect) = runtime.frame().pressed_area().unwrap();
    runtime.pointer_up(fx, fy);
    runtime.render().unwrap();
    assert_eq!(offset_of(&runtime), 0);

    let x = rect.0 + 2;
    let y = rect.1 + rect.3 / 2;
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
    runtime
        .dispatch(Event::PointerMove {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x,
            y: y + 180,
        })
        .unwrap();
    runtime
        .dispatch(Event::PointerUp {
            button: PointerButton::Primary,
            pointer: kairux::runtime::PointerId::PRIMARY,
            device: kairux::runtime::PointerDevice::Mouse,
            time_us: 0,
            modifiers: Default::default(),
            x,
            y: y + 180,
        })
        .unwrap();
    runtime.render().unwrap();
    assert_eq!(
        offset_of(&runtime),
        0,
        "el arrastre vertical capturado por el campo no desplaza el scroll exterior"
    );
    let state = runtime
        .widget_state::<TextFieldState>(&key("scrolled"))
        .unwrap();
    assert_eq!(state.controller().text(), "Hola, Kairux");
    assert_eq!(
        state.controller().selection().start(),
        state.controller().selection().end(),
        "misma x ⇒ selección colapsada por proyección"
    );
    assert_eq!(runtime.focused_widget(), Some(&key("scrolled")));

    // Cancelar un gesto a mitad no pierde el foco lógico.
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
    runtime
        .dispatch(Event::PointerCancel {
            pointer: kairux::runtime::PointerId::PRIMARY,
            time_us: 0,
        })
        .unwrap();
    assert_eq!(runtime.focused_widget(), Some(&key("scrolled")));

    // La rueda sobre el campo sí desplaza la región exterior.
    runtime
        .dispatch(Event::Scroll {
            x: rect.0 + rect.2 / 2,
            y,
            delta: 120,
            horizontal_delta: 0,
        })
        .unwrap();
    runtime.render().unwrap();
    assert!(
        offset_of(&runtime) > 0,
        "la rueda desplaza el VerticalScroll: {}",
        offset_of(&runtime)
    );
}
