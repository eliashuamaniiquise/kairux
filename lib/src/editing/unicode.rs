//! Conversiones seguras UTF-8 ⇄ UTF-16 y utilidades de frontera.
//!
//! Política ante posiciones UTF-16 dentro de un par sustituto:
//! error explícito `EditError::SurrogateSplit` (sin ajuste
//! silencioso): quien llama decide cómo recuperarse. Ninguna
//! conversión divide un valor escalar Unicode.

use super::controller::EditError;

/// ¿Es `offset` una frontera UTF-8 válida dentro de `text`?
pub fn is_valid_offset(text: &str, offset: usize) -> bool {
    offset <= text.len() && text.is_char_boundary(offset)
}

/// Clampa `offset` a `[0, len]` y lo baja a la frontera anterior.
pub fn clamp_to_boundary(text: &str, offset: usize) -> usize {
    let mut clamped = offset.min(text.len());
    while clamped > 0 && !text.is_char_boundary(clamped) {
        clamped -= 1;
    }
    clamped
}

/// Número de valores escalares Unicode (`char::count`).
pub fn scalar_count(text: &str) -> usize {
    text.chars().count()
}

/// Longitud en unidades UTF-16.
pub fn utf16_len(text: &str) -> usize {
    text.chars().map(|c| c.len_utf16()).sum()
}

/// Offset UTF-8 → posición UTF-16. Error si el offset no es
/// una frontera válida.
pub fn utf8_offset_to_utf16(text: &str, byte_offset: usize) -> Result<usize, EditError> {
    if byte_offset > text.len() {
        return Err(EditError::InvalidOffset {
            offset: byte_offset,
        });
    }
    if !text.is_char_boundary(byte_offset) {
        return Err(EditError::NotCharBoundary {
            offset: byte_offset,
        });
    }
    Ok(text[..byte_offset].chars().map(|c| c.len_utf16()).sum())
}

/// Posición UTF-16 → offset UTF-8. Error si excede la longitud
/// o cae dentro de un par sustituto (sin dividir el escalar).
pub fn utf16_offset_to_utf8(text: &str, utf16_offset: usize) -> Result<usize, EditError> {
    let mut units = 0usize;
    for (byte_index, ch) in text.char_indices() {
        if units == utf16_offset {
            return Ok(byte_index);
        }
        let width = ch.len_utf16();
        if width == 2 && utf16_offset == units + 1 {
            return Err(EditError::SurrogateSplit {
                utf16_offset,
                byte_offset: byte_index,
            });
        }
        units += width;
    }
    if units == utf16_offset {
        Ok(text.len())
    } else {
        Err(EditError::InvalidUtf16Offset {
            offset: utf16_offset,
            len_utf16: units,
        })
    }
}

/// Extended grapheme cluster segmentation lives in the
/// typography engine (`typography::unicode`); editing
/// re-exports it so offsets stay in one canonical place.
pub use crate::typography::{
    grapheme_boundaries, next_grapheme_boundary, prev_grapheme_boundary,
};
