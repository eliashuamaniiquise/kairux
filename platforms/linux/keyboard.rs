//! Adaptador de teclado Linux (X11/XIM) hacia el contrato del
//! Runtime (`TextInput`/`EditCommand`/foco).
//!
//! - La distribución de teclado es del sistema operativo: aquí
//!   solo se consume el KeySym y el texto confirmado que Xlib
//!   resuelve (sin tabla de layout propia).
//! - Ruta principal: XIM (`XOpenIM`/`XCreateIC` +
//!   `XFilterEvent` + `Xutf8LookupString`) con estilo
//!   `XIMPreeditNothing | XIMStatusNothing`: solo llega texto
//!   confirmado, sin preedit visible en esta fase. Ojo:
//!   `Xutf8LookupString(NULL, …)` y `XmbLookupString(NULL, …)`
//!   **fallan con SIGSEGV** en la libX11 instalada (verificado
//!   por sonda C), así que sin XIM se usa `XLookupString`
//!   (sin IC), cuyo resultado sigue la codificación del locale
//!   y se valida como UTF-8 (inválido ⇒ se descarta).
//! - Una pulsación produce **como máximo una** acción: primero
//!   los KeySym de control/navegación/foco; el texto confirmado
//!   solo para el resto. Sin texto derivado de una tecla de
//!   control (Backspace no inserta `\b`, Tab no inserta `\t`).
//! - Escape ⇒ Back request (Phase 07D): the Runtime closes
//!   the IME, overlays or navigation first and only then
//!   clears logical focus; it never closes the app. Enter ⇒ sin
//!   efecto: no hay consumidor de «confirmar» en campos de una
//!   línea (sin formularios en esta fase) y nunca se inserta
//!   un salto de línea.

use std::ptr;

use super::x11::*;
use crate::editing::EditCommand;

// KeySyms de keysymdef.h (verificados contra el header instalado).
const XK_TAB: KeySym = 0xff09;
const XK_ISO_LEFT_TAB: KeySym = 0xfe20;
const XK_ESCAPE: KeySym = 0xff1b;
const XK_RETURN: KeySym = 0xff0d;
const XK_KP_ENTER: KeySym = 0xff8d;
const XK_BACKSPACE: KeySym = 0xff08;
const XK_DELETE: KeySym = 0xffff;
const XK_LEFT: KeySym = 0xff51;
const XK_RIGHT: KeySym = 0xff53;
const XK_HOME: KeySym = 0xff50;
const XK_UP: KeySym = 0xff52;
const XK_DOWN: KeySym = 0xff54;
const XK_END: KeySym = 0xff57;
/// `a`/`A` en minúscula/mayúscula (con Ctrl+state, libX11 devuelve
/// el KeySym base: 0x61 para Ctrl+A, verificado por sonda).
const XK_A_LOWER: KeySym = 0x61;
const XK_A_UPPER: KeySym = 0x41;
/// Rango de teclas muertas (dead_grave…dead_semivoiced_sound).
const DEAD_RANGE: std::ops::RangeInclusive<KeySym> = 0xfe50..=0xfe5f;

/// Acción derivada de una pulsación: como máximo una por tecla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum KeyAction {
    /// Texto confirmado (UTF-8 válido) para `Event::TextInput`.
    Text(String),
    /// Comando de edición para `Event::EditCommand`.
    Command(EditCommand),
    /// `Event::FocusNext` (Tab).
    FocusNext,
    /// `Event::FocusPrevious` (Shift+Tab).
    FocusPrevious,
    /// `Event::BackRequested` (Escape, Phase 07D).
    ClearFocus,
    /// Sin efecto (tecla muerta en curso, Enter, F1…, atajo no
    /// implementado, evento consumido por el IM sin confirmar).
    None,
}

/// Modificadores relevantes de `XKeyEvent.state`. Caps Lock no
/// se interpreta: lo resuelve la traducción del sistema.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Modifiers {
    pub(super) shift: bool,
    pub(super) control: bool,
    pub(super) alt: bool,
    /// Mod5Mask: transporta AltGr en los mapas XKB habituales.
    /// Su presencia inhibe los atajos Ctrl+… para no bloquear
    /// caracteres válidos generados con AltGr.
    pub(super) altgr: bool,
}

impl Modifiers {
    pub(super) fn from_state(state: c_uint) -> Self {
        Self {
            shift: state & SHIFT_MASK != 0,
            control: state & CONTROL_MASK != 0,
            alt: state & MOD1_MASK != 0,
            altgr: state & MOD5_MASK != 0,
        }
    }
}

/// Clasificación pura de una pulsación ya traducida por Xlib.
/// `text` es el texto confirmado del lookup (`None` si el
/// estado no devolvió caracteres, p. ej. tecla muerta en curso
/// o solo KeySym). Función sin FFI: cubierta por tests unitarios
/// que simulan la traducción; la recepción real por X11 se
/// validó aparte (sonda C + inyección de eventos + prueba manual).
pub(super) fn classify(keysym: KeySym, modifiers: Modifiers, text: Option<String>) -> KeyAction {
    match keysym {
        XK_TAB => {
            if modifiers.shift {
                KeyAction::FocusPrevious
            } else {
                KeyAction::FocusNext
            }
        }
        XK_ISO_LEFT_TAB => KeyAction::FocusPrevious,
        XK_ESCAPE => KeyAction::ClearFocus,
        // Enter: line break command. Single-line fields
        // ignore it (their policy); multiline consumers
        // (code editor) insert the newline.
        XK_RETURN | XK_KP_ENTER => KeyAction::Command(EditCommand::InsertNewline),
        XK_BACKSPACE => KeyAction::Command(EditCommand::Backspace),
        XK_DELETE => KeyAction::Command(EditCommand::Delete),
        XK_LEFT => KeyAction::Command(if modifiers.shift {
            EditCommand::ExtendSelectionLeft
        } else {
            EditCommand::MoveLeft
        }),
        XK_RIGHT => KeyAction::Command(if modifiers.shift {
            EditCommand::ExtendSelectionRight
        } else {
            EditCommand::MoveRight
        }),
        XK_HOME => KeyAction::Command(if modifiers.shift {
            EditCommand::ExtendSelectionStart
        } else {
            EditCommand::MoveStart
        }),
        XK_END => KeyAction::Command(if modifiers.shift {
            EditCommand::ExtendSelectionEnd
        } else {
            EditCommand::MoveEnd
        }),
        XK_UP => KeyAction::Command(if modifiers.shift {
            EditCommand::ExtendSelectionUp
        } else {
            EditCommand::MoveUp
        }),
        XK_DOWN => KeyAction::Command(if modifiers.shift {
            EditCommand::ExtendSelectionDown
        } else {
            EditCommand::MoveDown
        }),
        _ if DEAD_RANGE.contains(&keysym) => KeyAction::None,
        _ => {
            // Atajo acotado: solo Ctrl+A sin Alt/AltGr. Cualquier
            // otra combinación con Ctrl no produce texto (el
            // lookup de Ctrl+letra devuelve bytes de control).
            let shortcut = modifiers.control && !modifiers.altgr && !modifiers.alt;
            if shortcut {
                if keysym == XK_A_LOWER || keysym == XK_A_UPPER {
                    KeyAction::Command(EditCommand::SelectAll)
                } else {
                    KeyAction::None
                }
            } else {
                match text {
                    Some(text)
                        if !text.is_empty() && text.chars().all(|c| !c.is_control()) =>
                    {
                        KeyAction::Text(text)
                    }
                    _ => KeyAction::None,
                }
            }
        }
    }
}

/// Contexto de entrada XIM de la ventana. Si XIM no está
/// disponible (`im`/`ic` nulos), `translate` degrada a
/// `XLookupString` (locale) documentado en el módulo.
pub(super) struct KeyboardInput {
    im: Xim,
    ic: Xic,
}

impl KeyboardInput {
    pub(super) fn new(display: *mut Display, window: Window) -> Self {
        // La locale del proceso alimenta a XOpenIM/XLookupString:
        // sin esto, el texto multibyte puede no ser UTF-8.
        unsafe {
            setlocale(LC_ALL, c"".as_ptr());
            XSetLocaleModifiers(c"".as_ptr());
        }
        let im = unsafe { XOpenIM(display, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) };
        let ic = if im.is_null() {
            ptr::null_mut()
        } else {
            // Varargs de XCreateIC: (char*, estilo, char*, Window,
            // char*, Window, NULL) = XNInputStyle/XNClientWindow/
            // XNFocusWindow de Xlib.h.
            unsafe {
                XCreateIC(
                    im,
                    c"inputStyle".as_ptr(),
                    XIM_STYLE_NOTHING,
                    c"clientWindow".as_ptr(),
                    window,
                    c"focusWindow".as_ptr(),
                    window,
                    ptr::null::<c_void>(),
                )
            }
        };
        Self { im, ic }
    }

    /// Sincroniza el foco del contexto nativo con el de la
    /// ventana (separado del foco lógico del Runtime).
    pub(super) fn set_focus(&self, focused: bool) {
        if self.ic.is_null() {
            return;
        }
        unsafe {
            if focused {
                XSetICFocus(self.ic);
            } else {
                XUnsetICFocus(self.ic);
            }
        }
    }

    /// Traduce un `KeyPress` al contrato del Runtime. El evento
    /// se pasa por `XFilterEvent` antes del lookup: si el IM lo
    /// consume y no confirma texto (preedit en curso), no se
    /// emite nada sobre el buffer.
    pub(super) fn translate(&self, event: &mut XEvent, window: Window) -> KeyAction {
        let filtered = !self.ic.is_null() && unsafe { XFilterEvent(event, window) } != 0;
        let key = unsafe { event.key };
        let modifiers = Modifiers::from_state(key.state);
        let (keysym, text) = self.lookup(&key);
        if filtered && text.is_none() {
            return KeyAction::None;
        }
        classify(keysym, modifiers, text)
    }

    fn lookup(&self, key: &KeyEvent) -> (KeySym, Option<String>) {
        let mut buffer = vec![0u8; 64];
        let mut keysym: KeySym = 0;
        if self.ic.is_null() {
            // Sin XIM: la codificación es la del locale; la
            // validación UTF-8 posterior descarta lo demás.
            let mut compose = ComposeStatus::default();
            let bytes = unsafe {
                XLookupString(
                    key,
                    buffer.as_mut_ptr().cast::<c_char>(),
                    buffer.len() as c_int,
                    &mut keysym,
                    &mut compose,
                )
            };
            let text = valid_text(&buffer, bytes);
            (keysym, text)
        } else {
            let mut status: c_int = LOOKUP_NONE;
            let mut bytes = 0;
            // XBufferOverflow: el retorno es el tamaño necesario;
            // se reintenta con el buffer exacto (topes defensivos).
            for _ in 0..4 {
                bytes = unsafe {
                    Xutf8LookupString(
                        self.ic,
                        key,
                        buffer.as_mut_ptr().cast::<c_char>(),
                        buffer.len() as c_int,
                        &mut keysym,
                        &mut status,
                    )
                };
                if status != BUFFER_OVERFLOW {
                    break;
                }
                let needed = bytes.max(0) as usize;
                if needed == 0 || needed > 4096 {
                    bytes = 0;
                    break;
                }
                buffer.resize(needed, 0);
            }
            let text = if status == LOOKUP_CHARS || status == LOOKUP_BOTH {
                valid_text(&buffer, bytes)
            } else {
                None
            };
            (keysym, text)
        }
    }
}

impl Drop for KeyboardInput {
    fn drop(&mut self) {
        unsafe {
            if !self.ic.is_null() {
                XDestroyIC(self.ic);
            }
            if !self.im.is_null() {
                XCloseIM(self.im);
            }
        }
    }
}

fn valid_text(buffer: &[u8], bytes: c_int) -> Option<String> {
    let len = usize::try_from(bytes.max(0)).ok()?.min(buffer.len());
    if len == 0 {
        return None;
    }
    String::from_utf8(buffer[..len].to_vec()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mods() -> Modifiers {
        Modifiers::default()
    }

    fn with_control() -> Modifiers {
        Modifiers {
            control: true,
            ..Modifiers::default()
        }
    }

    #[test]
    fn modifiers_from_state_bits() {
        let m = Modifiers::from_state(SHIFT_MASK | MOD5_MASK);
        assert!(m.shift && m.altgr && !m.control && !m.alt);
        let m = Modifiers::from_state(CONTROL_MASK | MOD1_MASK);
        assert!(m.control && m.alt && !m.shift && !m.altgr);
        assert_eq!(Modifiers::from_state(0), Modifiers::default());
    }

    #[test]
    fn plain_text_passes_through() {
        assert_eq!(
            classify(0x61, mods(), Some("a".to_string())),
            KeyAction::Text("a".to_string())
        );
        assert_eq!(
            classify(
                0x41,
                Modifiers {
                    shift: true,
                    ..mods()
                },
                Some("A".to_string())
            ),
            KeyAction::Text("A".to_string())
        );
        // Acentuado multibyte confirmado por XIM.
        assert_eq!(
            classify(0xe1, mods(), Some("á".to_string())),
            KeyAction::Text("á".to_string())
        );
    }

    #[test]
    fn control_keysyms_win_over_lookup_bytes() {
        // El lookup de BackSpace devuelve "\u{8}": debe mandar el KeySym.
        assert_eq!(
            classify(XK_BACKSPACE, mods(), Some("\u{8}".to_string())),
            KeyAction::Command(EditCommand::Backspace)
        );
        assert_eq!(
            classify(XK_DELETE, mods(), Some("\u{7f}".to_string())),
            KeyAction::Command(EditCommand::Delete)
        );
        assert_eq!(
            classify(XK_TAB, mods(), Some("\t".to_string())),
            KeyAction::FocusNext
        );
    }

    #[test]
    fn navigation_and_shift_extension() {
        assert_eq!(
            classify(XK_LEFT, mods(), None),
            KeyAction::Command(EditCommand::MoveLeft)
        );
        assert_eq!(
            classify(
                XK_LEFT,
                Modifiers {
                    shift: true,
                    ..mods()
                },
                None
            ),
            KeyAction::Command(EditCommand::ExtendSelectionLeft)
        );
        assert_eq!(
            classify(
                XK_HOME,
                Modifiers {
                    shift: true,
                    ..mods()
                },
                None
            ),
            KeyAction::Command(EditCommand::ExtendSelectionStart)
        );
        assert_eq!(
            classify(XK_END, mods(), None),
            KeyAction::Command(EditCommand::MoveEnd)
        );
    }

    #[test]
    fn tab_and_escape_focus_policy() {
        assert_eq!(classify(XK_TAB, mods(), None), KeyAction::FocusNext);
        assert_eq!(
            classify(
                XK_TAB,
                Modifiers {
                    shift: true,
                    ..mods()
                },
                None
            ),
            KeyAction::FocusPrevious
        );
        assert_eq!(
            classify(XK_ISO_LEFT_TAB, mods(), None),
            KeyAction::FocusPrevious
        );
        assert_eq!(classify(XK_ESCAPE, mods(), None), KeyAction::ClearFocus);
    }

    #[test]
    fn ctrl_a_selects_all_but_other_ctrl_combos_are_silent() {
        assert_eq!(
            classify(XK_A_LOWER, with_control(), Some("\u{1}".to_string())),
            KeyAction::Command(EditCommand::SelectAll)
        );
        assert_eq!(
            classify(XK_A_UPPER, with_control(), None),
            KeyAction::Command(EditCommand::SelectAll)
        );
        // Ctrl+C: sin aceleradores globales todavía; tampoco se
        // inserta el byte de control que devuelve el lookup.
        assert_eq!(
            classify(0x63, with_control(), Some("\u{3}".to_string())),
            KeyAction::None
        );
    }

    #[test]
    fn altgr_characters_are_not_blocked_as_shortcuts() {
        // AltGr habitual en XKB: Mod5 presente (a menudo con
        // Control+Mod1 en el estado) y texto real confirmado.
        let altgr_euro = Modifiers {
            control: true,
            alt: true,
            altgr: true,
            ..Modifiers::default()
        };
        assert_eq!(
            classify(0x20ac, altgr_euro, Some("€".to_string())),
            KeyAction::Text("€".to_string())
        );
        // Sin Ctrl pero con AltGr tampoco hay atajo que bloquear.
        let only_altgr = Modifiers {
            altgr: true,
            ..mods()
        };
        assert_eq!(
            classify(0x61, only_altgr, Some("á".to_string())),
            KeyAction::Text("á".to_string())
        );
    }

    #[test]
    fn dead_keys_produce_nothing_and_enter_is_a_newline_command() {
        let dead_acute: KeySym = 0xfe51;
        assert_eq!(classify(dead_acute, mods(), None), KeyAction::None);
        // Enter is a newline command at this layer; the
        // single-line TextField policy ignores it there.
        assert_eq!(
            classify(XK_RETURN, mods(), Some("\n".to_string())),
            KeyAction::Command(EditCommand::InsertNewline)
        );
        assert_eq!(
            classify(XK_KP_ENTER, mods(), None),
            KeyAction::Command(EditCommand::InsertNewline)
        );
    }

    #[test]
    fn keysym_without_text_and_no_command_is_none() {
        // F1 (0xffbe) sin caracteres confirmados.
        assert_eq!(classify(0xffbe, mods(), None), KeyAction::None);
        // Byte de control suelto nunca se inserta como texto.
        assert_eq!(
            classify(0x61, mods(), Some("\u{1}".to_string())),
            KeyAction::None
        );
    }
}
