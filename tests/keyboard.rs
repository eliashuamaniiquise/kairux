//! Fase 8.7.4: flujo de teclado a nivel Runtime.
//!
//! Estas pruebas despachan las `Event` que el adaptador Linux
//! (`platforms/linux/keyboard.rs`) emite tras traducir Xlib —
//! es decir, simulan la traducción sin servidor X11. La
//! recepción real (XIM/XLookupString) se validó aparte en la
//! fase (sonda C de ABI/comportamiento, inyección de eventos
//! XSendEvent sobre la galería y procedimiento manual); aquí se
//! fija el contrato de extremo a extremo: pulsaciones →
//! TextInput/EditCommand/Focus → estado del editor.

use kairux::app::{AppConfig, Application};
use kairux::editing::EditCommand;
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, Runtime};
use kairux::widgets::{BuildContext, Column, TextField, TextFieldState, WidgetKey};
use kairux::{ButtonId, View};

fn config() -> AppConfig {
    "width = 400\nheight = 400\ntheme = light\nfont = roboto"
        .parse()
        .unwrap()
}

fn key(name: &str) -> WidgetKey {
    WidgetKey::new("kb", name)
}

struct KbApp;

impl Application for KbApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, _theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        Column::new()
            .spacing(8)
            .child(
                TextField::new(key("a"), ButtonId(910))
                    .placeholder("Campo A")
                    .build(ctx),
            )
            .child(
                TextField::new(key("b"), ButtonId(911))
                    .initial("B")
                    .build(ctx),
            )
            .child(
                TextField::new(key("off"), ButtonId(912))
                    .initial("off")
                    .enabled(false)
                    .build(ctx),
            )
            .child(
                TextField::new(key("ro"), ButtonId(913))
                    .initial("Solo")
                    .readonly(true)
                    .build(ctx),
            )
            .build()
    }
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

fn click_field<A: Application>(runtime: &mut Runtime<A>, id: ButtonId) {
    let (x, y) = find_point(runtime, id);
    runtime.pointer_down(x, y);
    assert!(runtime.pointer_up(x, y));
    runtime.render().unwrap();
}

fn text_of<A: Application>(runtime: &Runtime<A>, name: &str) -> String {
    runtime
        .widget_state::<TextFieldState>(&key(name))
        .map(|s| s.controller().text().to_string())
        .unwrap_or_default()
}

fn type_text<A: Application>(runtime: &mut Runtime<A>, text: &str) {
    // Un TextInput por pulsación confirmada, como emite el adaptador.
    runtime
        .dispatch(Event::TextInput(text.to_string()))
        .unwrap();
    runtime.render().unwrap();
}

fn command<A: Application>(runtime: &mut Runtime<A>, command: EditCommand) {
    runtime.dispatch(Event::EditCommand(command)).unwrap();
    runtime.render().unwrap();
}

#[test]
fn typing_stream_moves_deletes_and_replaces_selection() {
    let mut runtime = Runtime::new(config(), KbApp).unwrap();
    click_field(&mut runtime, ButtonId(910));
    assert_eq!(runtime.focused_widget(), Some(&key("a")));

    for ch in ["H", "o", "l", "a"] {
        type_text(&mut runtime, ch);
    }
    assert_eq!(text_of(&runtime, "a"), "Hola");
    // Chunk multibyte confirmado (p. ej. tras tecla muerta).
    type_text(&mut runtime, "áé");
    assert_eq!(text_of(&runtime, "a"), "Holaáé");

    command(&mut runtime, EditCommand::MoveLeft);
    command(&mut runtime, EditCommand::MoveLeft);
    command(&mut runtime, EditCommand::Backspace);
    assert_eq!(text_of(&runtime, "a"), "Holáé", "borra un escalar (la 'a'), no un byte");
    command(&mut runtime, EditCommand::Delete);
    assert_eq!(text_of(&runtime, "a"), "Holé", "Delete borra el escalar siguiente (á)");

    // Shift+→ ×2 y escribir sustituye la selección.
    command(&mut runtime, EditCommand::MoveStart);
    command(&mut runtime, EditCommand::ExtendSelectionRight);
    command(&mut runtime, EditCommand::ExtendSelectionRight);
    type_text(&mut runtime, "A");
    assert_eq!(text_of(&runtime, "a"), "Alé");

    // Ctrl+A (SelectAll) + escribir: sustituye todo.
    command(&mut runtime, EditCommand::SelectAll);
    type_text(&mut runtime, "Nuevo");
    assert_eq!(text_of(&runtime, "a"), "Nuevo");

    // El otro campo no se tocó.
    assert_eq!(text_of(&runtime, "b"), "B");
}

#[test]
fn shift_home_end_extend_and_delete() {
    let mut runtime = Runtime::new(config(), KbApp).unwrap();
    click_field(&mut runtime, ButtonId(910));
    type_text(&mut runtime, "Canción");
    command(&mut runtime, EditCommand::ExtendSelectionStart);
    let selected = runtime
        .widget_state::<TextFieldState>(&key("a"))
        .map(|s| s.controller().selected_text().to_string())
        .unwrap_or_default();
    assert_eq!(selected, "Canción", "Shift+Home desde el final selecciona todo");
    command(&mut runtime, EditCommand::Backspace);
    assert_eq!(text_of(&runtime, "a"), "");

    type_text(&mut runtime, "áéíóú");
    command(&mut runtime, EditCommand::MoveStart);
    command(&mut runtime, EditCommand::ExtendSelectionEnd);
    command(&mut runtime, EditCommand::Delete);
    assert_eq!(text_of(&runtime, "a"), "", "Shift+End + Delete vacía el campo");
}

#[test]
fn tab_skips_disabled_and_stops_at_last_escape_clears() {
    let mut runtime = Runtime::new(config(), KbApp).unwrap();
    click_field(&mut runtime, ButtonId(910));

    runtime.dispatch(Event::FocusNext).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.focused_widget(), Some(&key("b")));
    command(&mut runtime, EditCommand::MoveEnd);
    type_text(&mut runtime, "!");
    assert_eq!(text_of(&runtime, "b"), "B!");
    assert_eq!(text_of(&runtime, "a"), "", "la escritura va solo al destino enfocado");

    // Siguiente: salta el deshabilitado y llega al de solo lectura.
    runtime.dispatch(Event::FocusNext).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.focused_widget(), Some(&key("ro")));
    type_text(&mut runtime, "x");
    assert_eq!(text_of(&runtime, "ro"), "Solo", "solo lectura rechaza la inserción");
    command(&mut runtime, EditCommand::MoveStart);

    // Último destino: sin circular (política 8.7.1 conservada).
    runtime.dispatch(Event::FocusNext).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.focused_widget(), Some(&key("ro")));

    // Shift+Tab retrocede saltando el deshabilitado.
    runtime.dispatch(Event::FocusPrevious).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.focused_widget(), Some(&key("b")));

    // Escape ⇒ FocusCleared: el texto ya no llega a ningún campo.
    runtime.dispatch(Event::FocusCleared).unwrap();
    runtime.render().unwrap();
    assert_eq!(runtime.focused_widget(), None);
    let outcome = runtime
        .dispatch(Event::TextInput("z".to_string()))
        .unwrap();
    assert_eq!(outcome, kairux::runtime::EventOutcome::default());
    assert_eq!(text_of(&runtime, "b"), "B!");
}

#[test]
fn keyboard_input_requires_window_focus_and_active_runtime() {
    let mut runtime = Runtime::new(config(), KbApp).unwrap();
    click_field(&mut runtime, ButtonId(910));
    type_text(&mut runtime, "a");

    // Sin foco de ventana: ni texto ni comandos.
    runtime.set_window_focused(false);
    let outcome = runtime.dispatch(Event::TextInput("b".to_string())).unwrap();
    assert_eq!(outcome, kairux::runtime::EventOutcome::default());
    let outcome = runtime
        .dispatch(Event::EditCommand(EditCommand::Backspace))
        .unwrap();
    assert_eq!(outcome, kairux::runtime::EventOutcome::default());
    assert_eq!(text_of(&runtime, "a"), "a");
    runtime.set_window_focused(true);

    // Suspendido: sin edición; el foco lógico se conserva.
    runtime.pause().unwrap();
    runtime
        .dispatch(Event::TextInput("b".to_string()))
        .unwrap();
    assert_eq!(text_of(&runtime, "a"), "a");
    assert_eq!(runtime.focused_widget(), Some(&key("a")));
    runtime.resume().unwrap();
    type_text(&mut runtime, "b");
    assert_eq!(text_of(&runtime, "a"), "ab");

    // Operación sin efecto (Backspace al inicio) no pide render:
    // el host Linux no repinta tras una pulsación rechazada.
    command(&mut runtime, EditCommand::MoveStart);
    let outcome = runtime
        .dispatch(Event::EditCommand(EditCommand::Backspace))
        .unwrap();
    assert_eq!(outcome, kairux::runtime::EventOutcome::default());
    assert_eq!(text_of(&runtime, "a"), "ab");
}

#[test]
fn clipboard_copy_cut_paste_through_registered_provider() {
    use std::sync::{Arc, Mutex};

    use kairux::editing::{Clipboard, ClipboardService};
    use kairux::runtime::{KeyChord, KeyCode, KeyModifiers};

    struct TestClipboard {
        text: Mutex<Option<String>>,
    }
    impl Clipboard for TestClipboard {
        fn set_text(&self, text: &str) {
            *self.text.lock().unwrap() = Some(text.to_string());
        }
        fn get_text(&self) -> Option<String> {
            self.text.lock().unwrap().clone()
        }
    }

    fn chord(code: KeyCode) -> Event {
        Event::Key {
            chord: KeyChord {
                code,
                modifiers: KeyModifiers {
                    control: true,
                    ..KeyModifiers::default()
                },
            },
        }
    }

    let provider = Arc::new(TestClipboard {
        text: Mutex::new(None),
    });
    let mut runtime = Runtime::new(config(), KbApp).unwrap();
    runtime.provide_service(Arc::new(ClipboardService(provider.clone())));

    click_field(&mut runtime, ButtonId(910));
    type_text(&mut runtime, "hola");
    command(&mut runtime, EditCommand::SelectAll);

    // Ctrl+C copies the selection without editing.
    runtime.dispatch(chord(KeyCode::Char('c'))).unwrap();
    runtime.render().unwrap();
    assert_eq!(provider.get_text().as_deref(), Some("hola"));
    assert_eq!(text_of(&runtime, "a"), "hola");

    // Ctrl+X copies and removes the selection.
    runtime.dispatch(chord(KeyCode::Char('x'))).unwrap();
    runtime.render().unwrap();
    assert_eq!(provider.get_text().as_deref(), Some("hola"));
    assert_eq!(text_of(&runtime, "a"), "");

    // Ctrl+V pastes the provider text at the cursor.
    provider.set_text("¡pegado!");
    runtime.dispatch(chord(KeyCode::Char('v'))).unwrap();
    runtime.render().unwrap();
    assert_eq!(text_of(&runtime, "a"), "¡pegado!");

    // Readonly field: copy works, cut cannot delete.
    click_field(&mut runtime, ButtonId(913));
    command(&mut runtime, EditCommand::SelectAll);
    runtime.dispatch(chord(KeyCode::Char('x'))).unwrap();
    runtime.render().unwrap();
    assert_eq!(provider.get_text().as_deref(), Some("Solo"));
    assert_eq!(text_of(&runtime, "ro"), "Solo");
}

#[test]
fn clipboard_chords_are_inert_without_provider() {
    use kairux::runtime::{KeyChord, KeyCode, KeyModifiers};

    let mut runtime = Runtime::new(config(), KbApp).unwrap();
    click_field(&mut runtime, ButtonId(910));
    type_text(&mut runtime, "hola");
    command(&mut runtime, EditCommand::SelectAll);
    for ch in ['c', 'x', 'v'] {
        runtime
            .dispatch(Event::Key {
                chord: KeyChord {
                    code: KeyCode::Char(ch),
                    modifiers: KeyModifiers {
                        control: true,
                        ..KeyModifiers::default()
                    },
                },
            })
            .unwrap();
        runtime.render().unwrap();
    }
    // Historical behavior: no provider, no clipboard
    // effect, and the control chords never insert text.
    assert_eq!(text_of(&runtime, "a"), "hola");
}
