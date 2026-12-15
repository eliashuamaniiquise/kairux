//! Linux (X11/XIM) keyboard adapter toward the Runtime
//! contract (`TextInput`/`EditCommand`/focus).
//!
//! - The keyboard layout belongs to the operating system: here
//!   only the KeySym and the confirmed text that Xlib
//!   resolves are consumed (no layout table of our own).
//! - Main path: XIM (`XOpenIM`/`XCreateIC` +
//!   `XFilterEvent` + `Xutf8LookupString`) with style
//!   `XIMPreeditNothing | XIMStatusNothing`: only confirmed text
//!   arrives, with no visible preedit in this phase. Note:
//!   `Xutf8LookupString(NULL, …)` and `XmbLookupString(NULL, …)`
//!   **fail with SIGSEGV** in the installed libX11 (verified
//!   by a C probe), so without XIM `XLookupString` is used
//!   (no IC), whose result follows the locale encoding
//!   and is validated as UTF-8 (invalid ⇒ discarded).
//! - One press produces **at most one** action: first
//!   control/navigation/focus KeySyms; confirmed text
//!   only for the rest. No text derived from a control
//!   key (Backspace does not insert `\b`, Tab does not insert `\t`).
//! - Phase 07G: every press becomes a typed
//!   `Event::Key { chord }` (multi-char IME commits stay
//!   `Text`); the Runtime resolves focus traversal,
//!   editing, shortcuts, focused-control keys and
//!   activation centrally — this adapter only maps
//!   KeySym+modifiers+confirmed text to logical codes.

use std::ptr;

use super::x11::*;
use crate::runtime::{KeyChord, KeyCode, KeyModifiers};

// KeySyms from keysymdef.h (verified against the installed header).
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
const XK_PAGE_UP: KeySym = 0xff55;
const XK_PAGE_DOWN: KeySym = 0xff56;
/// `a`/`A` in lowercase/uppercase (with Ctrl+state, libX11 returns
/// the base KeySym: 0x61 for Ctrl+A, verified by probe).
/// Dead-key range (dead_grave…dead_semivoiced_sound).
const DEAD_RANGE: std::ops::RangeInclusive<KeySym> = 0xfe50..=0xfe5f;

/// Action derived from a press: at most one per key.
/// Resolution policy (shortcuts, focus, editing,
/// activation) lives in the Runtime (Phase 07G).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum KeyAction {
    /// Typed key press for `Event::Key`.
    Key(KeyChord),
    /// Multi-character confirmed commit (IME) for
    /// `Event::TextInput`.
    Text(String),
    /// No effect (dead key in progress, F1…, event
    /// consumed by the IM without confirming).
    None,
}

/// Relevant modifiers of `XKeyEvent.state`. Caps Lock is not
/// interpreted: system translation resolves it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Modifiers {
    pub(super) shift: bool,
    pub(super) control: bool,
    pub(super) alt: bool,
    /// Mod5Mask: carries AltGr in the usual XKB maps.
    /// Its presence inhibits Ctrl+… shortcuts so as not to block
    /// valid characters generated with AltGr.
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

/// Pure classification of a press already translated by Xlib.
/// `text` is the confirmed lookup text (`None` if the
/// state returned no characters, e.g. a dead key in progress
/// or KeySym only). FFI-free function: covered by unit tests
/// that simulate translation; real reception over X11 was
/// validated separately (C probe + event injection + manual test).
pub(super) fn classify(keysym: KeySym, modifiers: Modifiers, text: Option<String>) -> KeyAction {
    let km = KeyModifiers {
        shift: modifiers.shift,
        control: modifiers.control,
        alt: modifiers.alt,
        meta: false,
        alt_gr: modifiers.altgr,
    };
    let chord = |code: KeyCode| {
        KeyAction::Key(KeyChord {
            code,
            modifiers: km,
        })
    };
    match keysym {
        XK_TAB => chord(KeyCode::Tab),
        XK_ISO_LEFT_TAB => KeyAction::Key(KeyChord {
            code: KeyCode::Tab,
            modifiers: KeyModifiers { shift: true, ..km },
        }),
        XK_ESCAPE => chord(KeyCode::Escape),
        XK_RETURN | XK_KP_ENTER => chord(KeyCode::Enter),
        XK_BACKSPACE => chord(KeyCode::Backspace),
        XK_DELETE => chord(KeyCode::Delete),
        XK_LEFT => chord(KeyCode::ArrowLeft),
        XK_RIGHT => chord(KeyCode::ArrowRight),
        XK_UP => chord(KeyCode::ArrowUp),
        XK_DOWN => chord(KeyCode::ArrowDown),
        XK_HOME => chord(KeyCode::Home),
        XK_END => chord(KeyCode::End),
        XK_PAGE_UP => chord(KeyCode::PageUp),
        XK_PAGE_DOWN => chord(KeyCode::PageDown),
        _ if DEAD_RANGE.contains(&keysym) => KeyAction::None,
        _ => {
            // Confirmed text wins for ordinary keys; the
            // Runtime decides insertion vs. shortcuts. A
            // single char becomes a typed Char chord;
            // multi-char IME commits stay Text.
            if let Some(text) =
                text.filter(|text| !text.is_empty() && text.chars().all(|c| !c.is_control()))
            {
                let mut chars = text.chars();
                let first = chars.next().expect("non-empty checked");
                return if chars.next().is_none() {
                    chord(KeyCode::Char(first))
                } else {
                    KeyAction::Text(text)
                };
            }
            // No usable text (e.g. Ctrl+letter lookups
            // return control bytes): fall back to the
            // printable-ASCII KeySym so Ctrl chords stay
            // typed and the Runtime can resolve them.
            if (0x20..=0x7e).contains(&keysym) {
                let ch = char::from_u32(keysym as u32).expect("ascii range");
                return chord(KeyCode::Char(ch));
            }
            KeyAction::None
        }
    }
}

/// Window XIM input context. If XIM is not
/// available (`im`/`ic` null), `translate` degrades to
/// `XLookupString` (locale) as documented in the module.
pub(super) struct KeyboardInput {
    im: Xim,
    ic: Xic,
}

impl KeyboardInput {
    pub(super) fn new(display: *mut Display, window: Window) -> Self {
        // The process locale feeds XOpenIM/XLookupString:
        // without this, multibyte text may not be UTF-8.
        unsafe {
            setlocale(LC_ALL, c"".as_ptr());
            XSetLocaleModifiers(c"".as_ptr());
        }
        let im = unsafe { XOpenIM(display, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) };
        let ic = if im.is_null() {
            ptr::null_mut()
        } else {
            // XCreateIC varargs: (char*, style, char*, Window,
            // char*, Window, NULL) = XNInputStyle/XNClientWindow/
            // XNFocusWindow from Xlib.h.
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

    /// Syncs the native context focus with the window's
    /// (separate from the Runtime's logical focus).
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

    /// Translates a `KeyPress` to the Runtime contract. The event
    /// passes through `XFilterEvent` before lookup: if the IM
    /// consumes it and confirms no text (preedit in progress), nothing
    /// is emitted from the buffer.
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
            // Without XIM: the encoding is the locale's; later
            // UTF-8 validation discards anything else.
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
            // XBufferOverflow: the return value is the needed size;
            // retry with the exact buffer (defensive caps).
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

    fn key(code: KeyCode, modifiers: Modifiers) -> KeyAction {
        KeyAction::Key(KeyChord {
            code,
            modifiers: KeyModifiers {
                shift: modifiers.shift,
                control: modifiers.control,
                alt: modifiers.alt,
                meta: false,
                alt_gr: modifiers.altgr,
            },
        })
    }

    fn plain(code: KeyCode) -> KeyAction {
        key(code, mods())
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
            plain(KeyCode::Char('a'))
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
            key(
                KeyCode::Char('A'),
                Modifiers {
                    shift: true,
                    ..mods()
                }
            )
        );
        // Multibyte accented character confirmed by XIM.
        assert_eq!(
            classify(0xe1, mods(), Some("á".to_string())),
            plain(KeyCode::Char('á'))
        );
    }

    #[test]
    fn control_keysyms_win_over_lookup_bytes() {
        // The BackSpace lookup returns "\u{8}": the KeySym must win.
        assert_eq!(
            classify(XK_BACKSPACE, mods(), Some("\u{8}".to_string())),
            plain(KeyCode::Backspace)
        );
        assert_eq!(
            classify(XK_DELETE, mods(), Some("\u{7f}".to_string())),
            plain(KeyCode::Delete)
        );
        assert_eq!(
            classify(XK_TAB, mods(), Some("\t".to_string())),
            plain(KeyCode::Tab)
        );
    }

    #[test]
    fn navigation_and_shift_extension() {
        assert_eq!(classify(XK_LEFT, mods(), None), plain(KeyCode::ArrowLeft));
        assert_eq!(
            classify(
                XK_LEFT,
                Modifiers {
                    shift: true,
                    ..mods()
                },
                None
            ),
            key(
                KeyCode::ArrowLeft,
                Modifiers {
                    shift: true,
                    ..mods()
                }
            )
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
            key(
                KeyCode::Home,
                Modifiers {
                    shift: true,
                    ..mods()
                }
            )
        );
        assert_eq!(classify(XK_END, mods(), None), plain(KeyCode::End));
    }

    #[test]
    fn tab_and_escape_focus_policy() {
        assert_eq!(classify(XK_TAB, mods(), None), plain(KeyCode::Tab));
        assert_eq!(
            classify(
                XK_TAB,
                Modifiers {
                    shift: true,
                    ..mods()
                },
                None
            ),
            key(
                KeyCode::Tab,
                Modifiers {
                    shift: true,
                    ..mods()
                }
            )
        );
        assert_eq!(
            classify(XK_ISO_LEFT_TAB, mods(), None),
            key(
                KeyCode::Tab,
                Modifiers {
                    shift: true,
                    ..mods()
                }
            )
        );
        assert_eq!(classify(XK_ESCAPE, mods(), None), plain(KeyCode::Escape));
    }

    #[test]
    fn ctrl_a_selects_all_but_other_ctrl_combos_are_silent() {
        assert_eq!(
            classify(0x61, with_control(), Some("\u{1}".to_string())),
            key(KeyCode::Char('a'), with_control())
        );
        assert_eq!(
            classify(0x41, with_control(), None),
            key(KeyCode::Char('A'), with_control())
        );
        // Ctrl+C stays a typed chord; the Runtime decides
        // (no shortcut registered -> silence, and the
        // lookup's control byte is never inserted).
        assert_eq!(
            classify(0x63, with_control(), Some("\u{3}".to_string())),
            key(KeyCode::Char('c'), with_control())
        );
    }

    #[test]
    fn altgr_characters_are_not_blocked_as_shortcuts() {
        // AltGr as usual in XKB: Mod5 present (often with
        // Control+Mod1 in the state) and real confirmed text.
        let altgr_euro = Modifiers {
            control: true,
            alt: true,
            altgr: true,
            ..Modifiers::default()
        };
        assert_eq!(
            classify(0x20ac, altgr_euro, Some("€".to_string())),
            key(KeyCode::Char('€'), altgr_euro)
        );
        // Without Ctrl but with AltGr there is likewise no shortcut to block.
        let only_altgr = Modifiers {
            altgr: true,
            ..mods()
        };
        assert_eq!(
            classify(0x61, only_altgr, Some("á".to_string())),
            key(KeyCode::Char('á'), only_altgr)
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
            plain(KeyCode::Enter)
        );
        assert_eq!(classify(XK_KP_ENTER, mods(), None), plain(KeyCode::Enter));
    }

    #[test]
    fn keysym_without_text_and_no_command_is_none() {
        // F1 (0xffbe) with no confirmed characters.
        assert_eq!(classify(0xffbe, mods(), None), KeyAction::None);
        // A lone control byte from lookup never becomes
        // text; the printable KeySym still yields a typed
        // Char chord for the Runtime to resolve.
        assert_eq!(
            classify(0x61, mods(), Some("\u{1}".to_string())),
            plain(KeyCode::Char('a'))
        );
    }
}
