//! Pure Win32 keyboard translation (WIN-01): virtual-key
//! codes, a modifier snapshot, and `WM_CHAR` UTF-16 units
//! mapped onto the Runtime contract — the same shape as
//! the Linux adapter (`platforms/linux/keyboard.rs`):
//! at most one action per press, control/navigation keys
//! first, confirmed text only for the rest, dead keys
//! produce nothing. No FFI lives here; the host feeds
//! `GetKeyState` snapshots and message parameters in, so
//! every rule is unit-tested on any host.

use crate::runtime::{KeyCode, KeyModifiers};

// Virtual-key codes (WinUser.h).
pub(crate) const VK_BACK: u32 = 0x08;
pub(crate) const VK_TAB: u32 = 0x09;
pub(crate) const VK_RETURN: u32 = 0x0d;
pub(crate) const VK_SHIFT: u32 = 0x10;
pub(crate) const VK_CONTROL: u32 = 0x11;
pub(crate) const VK_MENU: u32 = 0x12;
pub(crate) const VK_CAPITAL: u32 = 0x14;
pub(crate) const VK_ESCAPE: u32 = 0x1b;
pub(crate) const VK_SPACE: u32 = 0x20;
pub(crate) const VK_PRIOR: u32 = 0x21;
pub(crate) const VK_NEXT: u32 = 0x22;
pub(crate) const VK_END: u32 = 0x23;
pub(crate) const VK_HOME: u32 = 0x24;
pub(crate) const VK_LEFT: u32 = 0x25;
pub(crate) const VK_UP: u32 = 0x26;
pub(crate) const VK_RIGHT: u32 = 0x27;
pub(crate) const VK_DOWN: u32 = 0x28;
pub(crate) const VK_INSERT: u32 = 0x2d;
pub(crate) const VK_DELETE: u32 = 0x2e;
pub(crate) const VK_LWIN: u32 = 0x5b;
pub(crate) const VK_RWIN: u32 = 0x5c;
pub(crate) const VK_F1: u32 = 0x70;
pub(crate) const VK_F4: u32 = 0x73;
pub(crate) const VK_F12: u32 = 0x7b;
pub(crate) const VK_LSHIFT: u32 = 0xa0;
pub(crate) const VK_RSHIFT: u32 = 0xa1;
pub(crate) const VK_LCONTROL: u32 = 0xa2;
pub(crate) const VK_RCONTROL: u32 = 0xa3;
pub(crate) const VK_LMENU: u32 = 0xa4;
pub(crate) const VK_RMENU: u32 = 0xa5;

/// Action derived from one native key press: at most one
/// per press, mirroring the Linux adapter's policy. The
/// host consumes the message for every variant except
/// `PassThrough` (system shortcuts keep OS behavior).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyAction {
    /// Typed press for `Event::Key` (control/navigation keys).
    Control(KeyCode),
    /// Typed character chord for Ctrl/Alt combinations
    /// whose base character is layout-independent
    /// (letters and digits): the Runtime resolves
    /// shortcuts and editing commands from it.
    TypedChar(char),
    /// Ordinary printable press: the host runs
    /// `TranslateMessage` so the OS layout engine (dead
    /// keys, AltGr composition, supplementary planes)
    /// produces the `WM_CHAR` units that become text.
    Text,
    /// Keep default processing: Alt+F4, Alt+Space and
    /// Windows-key combinations belong to the OS.
    PassThrough,
    /// Consume silently: modifier keys themselves and
    /// keys with no Runtime representation (Insert is
    /// deferred: `KeyCode` has no Insert).
    None,
}

/// Modifier snapshot from raw key states. Right Alt means
/// AltGr on international layouts: the simulated
/// Ctrl+Alt pair it produces is reported as `alt_gr` only,
/// so composing characters are never blocked as shortcuts
/// (same policy as X11 Mod5). Caps Lock is not reported:
/// case is resolved by the OS text translation.
pub(crate) fn modifiers_from_states(
    shift: bool,
    control: bool,
    alt: bool,
    meta: bool,
    right_alt: bool,
) -> KeyModifiers {
    KeyModifiers {
        shift,
        control: control && !right_alt,
        alt: alt && !right_alt,
        meta,
        alt_gr: right_alt,
    }
}

/// Classifies one `WM_KEYDOWN`/`WM_SYSKEYDOWN` press.
pub(crate) fn classify(vk: u32, modifiers: KeyModifiers) -> KeyAction {
    // Modifier and lock keys carry no action of their own;
    // the next press snapshots them.
    match vk {
        VK_SHIFT | VK_CONTROL | VK_MENU | VK_CAPITAL | VK_LWIN | VK_RWIN | VK_LSHIFT
        | VK_RSHIFT | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_INSERT => {
            return KeyAction::None;
        }
        _ => {}
    }
    // Windows-key combinations are OS shortcuts.
    if modifiers.meta {
        return KeyAction::PassThrough;
    }
    // System menu / close gestures stay with the OS.
    if modifiers.alt && (vk == VK_F4 || vk == VK_SPACE) {
        return KeyAction::PassThrough;
    }
    let control = match vk {
        VK_BACK => Some(KeyCode::Backspace),
        VK_TAB => Some(KeyCode::Tab),
        VK_RETURN => Some(KeyCode::Enter),
        VK_ESCAPE => Some(KeyCode::Escape),
        VK_PRIOR => Some(KeyCode::PageUp),
        VK_NEXT => Some(KeyCode::PageDown),
        VK_END => Some(KeyCode::End),
        VK_HOME => Some(KeyCode::Home),
        VK_LEFT => Some(KeyCode::ArrowLeft),
        VK_UP => Some(KeyCode::ArrowUp),
        VK_RIGHT => Some(KeyCode::ArrowRight),
        VK_DOWN => Some(KeyCode::ArrowDown),
        VK_DELETE => Some(KeyCode::Delete),
        VK_F1..=VK_F12 => Some(KeyCode::F((vk - VK_F1 + 1) as u8)),
        VK_SPACE if modifiers.control && !modifiers.alt_gr => Some(KeyCode::Char(' ')),
        _ => None,
    };
    if let Some(code) = control {
        return KeyAction::Control(code);
    }
    // Letters and digits: with a command modifier the base
    // character is layout-independent and typed; otherwise
    // the OS translation path produces the text.
    let base_char = match vk {
        0x41..=0x5a => Some((vk - 0x41) as u8 + b'a'),
        0x30..=0x39 => Some((vk - 0x30) as u8 + b'0'),
        0x60..=0x69 => Some((vk - 0x60) as u8 + b'0'),
        _ => None,
    };
    if let Some(byte) = base_char {
        let ch = byte as char;
        if modifiers.alt_gr {
            return KeyAction::Text;
        }
        if modifiers.control || modifiers.alt {
            return KeyAction::TypedChar(ch);
        }
        return KeyAction::Text;
    }
    // Layout-dependent printable keys (OEM punctuation and
    // numpad operators): text arrives through WM_CHAR
    // only; Ctrl/Alt chords on them have no
    // layout-independent base character and are consumed.
    let printable = matches!(vk, 0xba..=0xc0 | 0xdb..=0xde | 0xe2 | 0x6a..=0x6f);
    if (printable || vk == VK_SPACE) && !(modifiers.control || modifiers.alt) {
        return KeyAction::Text;
    }
    KeyAction::None
}

/// UTF-16 code-unit accumulator for `WM_CHAR` messages:
/// supplementary-plane characters arrive as a high/low
/// surrogate pair across two messages. Invalid sequences
/// (lone surrogates) are dropped, never inserted, and any
/// pending half is discarded on the next non-surrogate
/// unit or explicit `reset` (focus changes).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SurrogateState(pub(crate) Option<u16>);

impl SurrogateState {
    pub(crate) fn reset(&mut self) {
        self.0 = None;
    }

    /// Feeds one `WM_CHAR` code unit; returns the completed
    /// character when one is formed.
    pub(crate) fn feed(&mut self, unit: u16) -> Option<char> {
        match unit {
            0xd800..=0xdbff => {
                self.0 = Some(unit);
                None
            }
            0xdc00..=0xdfff => {
                let high = self.0.take()?;
                char::decode_utf16(std::iter::once(high).chain(std::iter::once(unit)))
                    .next()
                    .and_then(Result::ok)
            }
            _ => {
                self.0 = None;
                char::from_u32(u32::from(unit))
            }
        }
    }
}

/// Bounded UTF-16 encoding for the clipboard: whole
/// scalar values only — a supplementary character that
/// would straddle the limit is dropped whole, never
/// split into a lone surrogate.
pub(crate) fn truncate_utf16_units(text: &str, max_units: usize) -> Vec<u16> {
    let mut units = Vec::new();
    for ch in text.chars() {
        let mut buf = [0u16; 2];
        let encoded = ch.encode_utf16(&mut buf);
        if units.len() + encoded.len() > max_units {
            break;
        }
        units.extend_from_slice(encoded);
    }
    units
}

/// Decodes bounded little-endian UTF-16 bytes (IME result
/// strings, clipboard text) lossily: unpaired surrogates
/// become U+FFFD, as `String::from_utf16_lossy` does.
pub(crate) fn decode_utf16le_bytes(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain() -> KeyModifiers {
        KeyModifiers::default()
    }
    fn ctrl() -> KeyModifiers {
        KeyModifiers {
            control: true,
            ..KeyModifiers::default()
        }
    }
    fn alt() -> KeyModifiers {
        KeyModifiers {
            alt: true,
            ..KeyModifiers::default()
        }
    }

    #[test]
    fn control_and_navigation_keys_are_typed() {
        assert_eq!(
            classify(VK_BACK, plain()),
            KeyAction::Control(KeyCode::Backspace)
        );
        assert_eq!(classify(VK_TAB, plain()), KeyAction::Control(KeyCode::Tab));
        assert_eq!(
            classify(
                VK_TAB,
                KeyModifiers {
                    shift: true,
                    ..plain()
                }
            ),
            KeyAction::Control(KeyCode::Tab)
        );
        assert_eq!(
            classify(VK_RETURN, plain()),
            KeyAction::Control(KeyCode::Enter)
        );
        assert_eq!(
            classify(VK_ESCAPE, plain()),
            KeyAction::Control(KeyCode::Escape)
        );
        assert_eq!(
            classify(VK_DELETE, plain()),
            KeyAction::Control(KeyCode::Delete)
        );
        assert_eq!(
            classify(VK_LEFT, plain()),
            KeyAction::Control(KeyCode::ArrowLeft)
        );
        assert_eq!(
            classify(VK_PRIOR, plain()),
            KeyAction::Control(KeyCode::PageUp)
        );
        assert_eq!(classify(VK_F1, plain()), KeyAction::Control(KeyCode::F(1)));
        assert_eq!(
            classify(VK_F12, plain()),
            KeyAction::Control(KeyCode::F(12))
        );
        assert_eq!(classify(VK_LSHIFT, plain()), KeyAction::None);
        assert_eq!(classify(VK_INSERT, plain()), KeyAction::None);
    }

    #[test]
    fn ctrl_letter_is_a_typed_chord_plain_letter_is_text() {
        assert_eq!(classify(0x41, ctrl()), KeyAction::TypedChar('a'));
        assert_eq!(classify(0x56, ctrl()), KeyAction::TypedChar('v'));
        assert_eq!(classify(0x41, plain()), KeyAction::Text);
        assert_eq!(classify(0x41, alt()), KeyAction::TypedChar('a'));
        // Ctrl+digit keeps its layout-independent base.
        assert_eq!(classify(0x31, ctrl()), KeyAction::TypedChar('1'));
    }

    #[test]
    fn altgr_is_text_not_a_shortcut() {
        // Right Alt physically sends Ctrl+Alt states on
        // international layouts; the snapshot normalizes
        // them to AltGr, and the press goes to text.
        let mods = modifiers_from_states(false, true, true, false, true);
        assert!(mods.alt_gr && !mods.control && !mods.alt);
        assert_eq!(classify(0x45, mods), KeyAction::Text); // E -> euro sign in WM_CHAR
        let plain_mods = modifiers_from_states(true, false, false, false, false);
        assert!(plain_mods.shift && !plain_mods.alt_gr);
    }

    #[test]
    fn system_shortcuts_pass_through() {
        assert_eq!(classify(VK_F4, alt()), KeyAction::PassThrough); // Alt+F4
        assert_eq!(classify(VK_SPACE, alt()), KeyAction::PassThrough); // Alt+Space
        let meta = KeyModifiers {
            meta: true,
            ..plain()
        };
        assert_eq!(classify(0x52, meta), KeyAction::PassThrough); // Win+R
        assert_eq!(classify(VK_LWIN, plain()), KeyAction::None);
    }

    #[test]
    fn oem_printable_keys_use_the_text_path() {
        // Spanish layout punctuation/dead keys (0xDE is the
        // apostrophe/dead-acute position): no typed chord,
        // the OS composition decides the character.
        assert_eq!(classify(0xDE, plain()), KeyAction::Text);
        assert_eq!(classify(0xBA, plain()), KeyAction::Text);
        assert_eq!(classify(0xE2, plain()), KeyAction::Text);
        assert_eq!(classify(0xBA, ctrl()), KeyAction::None);
    }

    #[test]
    fn wm_char_units_form_spanish_and_supplementary_chars() {
        let mut state = SurrogateState::default();
        assert_eq!(state.feed(0xE1), Some('á'));
        assert_eq!(state.feed(0x20AC), Some('€'));
        // Supplementary plane: high surrogate waits.
        assert_eq!(state.feed(0xD83D), None);
        assert_eq!(state.feed(0xDE00), Some('\u{1f600}'));
    }

    #[test]
    fn invalid_surrogate_sequences_are_dropped() {
        let mut state = SurrogateState::default();
        // Lone low surrogate: dropped.
        assert_eq!(state.feed(0xDE00), None);
        // High surrogate followed by a plain char: the
        // half pair is discarded, the char survives.
        assert_eq!(state.feed(0xD83D), None);
        assert_eq!(state.feed(u16::from(b'a')), Some('a'));
        // High followed by high: the latest high wins.
        assert_eq!(state.feed(0xD83D), None);
        assert_eq!(state.feed(0xD83D), None);
        assert_eq!(state.feed(0xDE00), Some('\u{1f600}'));
        // Reset (focus change) discards a pending half.
        assert_eq!(state.feed(0xD83D), None);
        state.reset();
        assert_eq!(state.feed(0xDE00), None);
    }

    #[test]
    fn clipboard_truncation_never_splits_surrogate_pairs() {
        // "a" + emoji (2 units) + "b" with room for 2:
        // the emoji does not fit whole, so it is dropped.
        assert_eq!(
            truncate_utf16_units("a\u{1f600}b", 2),
            vec![u16::from(b'a')]
        );
        assert_eq!(
            truncate_utf16_units("a\u{1f600}b", 3),
            vec![u16::from(b'a'), 0xD83D, 0xDE00]
        );
        assert_eq!(truncate_utf16_units("abc", 0), Vec::<u16>::new());
    }

    #[test]
    fn utf16le_bytes_decode_lossily() {
        // "€" + U+1F600 + lone high surrogate.
        let mut bytes = Vec::new();
        for unit in [0x20ACu16, 0xD83D, 0xDE00, 0xD83D] {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_utf16le_bytes(&bytes), "€\u{1f600}\u{fffd}");
    }
}
