//! Conversiones seguras UTF-8 ⇄ UTF-16 y utilidades de frontera.
//!
//! Política ante posiciones UTF-16 dentro de un par sustituto:
//! error explícito `EditError::SurrogateSplit` (sin ajuste
//! silencioso): quien llama decide cómo recuperarse. Ninguna
//! conversión divide un valor escalar Unicode.

use super::controller::EditError;
use super::unicode_tables::*;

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

// ---------------------------------------------------------------------
// Extended grapheme cluster segmentation (Unicode Standard Annex
// #29, pinned to Unicode 15.0.0 property data — see
// `unicode_tables`). This is deliberately *not* char-boundary
// segmentation: combining marks, Hangul jamo sequences, spacing
// marks, prepends, regional-indicator pairs and emoji ZWJ
// sequences stay in one cluster (GB1-GB13 of UAX #29 revision
// for 15.0; GB9c Indic conjuncts arrived in Unicode 15.1 and are
// a documented limitation at this pinned version).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Gcb {
    Control,
    Cr,
    Extend,
    L,
    Lf,
    Lv,
    Lvt,
    Prepend,
    RegionalIndicator,
    SpacingMark,
    T,
    V,
    Zwj,
    Other,
}

fn in_ranges(table: &[(u32, u32)], cp: u32) -> bool {
    // Sorted, non-overlapping ranges: binary search by start.
    let mut lo = 0usize;
    let mut hi = table.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (start, end) = table[mid];
        if cp < start {
            hi = mid;
        } else if cp > end {
            lo = mid + 1;
        } else {
            return true;
        }
    }
    false
}

fn gcb_class(character: char) -> Gcb {
    let cp = character as u32;
    if in_ranges(EXTEND, cp) {
        Gcb::Extend
    } else if in_ranges(CONTROL, cp) {
        Gcb::Control
    } else if in_ranges(CR, cp) {
        Gcb::Cr
    } else if in_ranges(LF, cp) {
        Gcb::Lf
    } else if in_ranges(HANGUL_L, cp) {
        Gcb::L
    } else if in_ranges(HANGUL_V, cp) {
        Gcb::V
    } else if in_ranges(HANGUL_T, cp) {
        Gcb::T
    } else if in_ranges(HANGUL_LV, cp) {
        Gcb::Lv
    } else if in_ranges(HANGUL_LVT, cp) {
        Gcb::Lvt
    } else if in_ranges(PREPEND, cp) {
        Gcb::Prepend
    } else if in_ranges(REGIONAL_INDICATOR, cp) {
        Gcb::RegionalIndicator
    } else if in_ranges(SPACING_MARK, cp) {
        Gcb::SpacingMark
    } else if in_ranges(ZWJ, cp) {
        Gcb::Zwj
    } else {
        Gcb::Other
    }
}

fn is_extended_pictographic(character: char) -> bool {
    in_ranges(EXTENDED_PICTOGRAPHIC, character as u32)
}

/// Byte offsets of every extended grapheme cluster boundary in
/// `text`, including 0 and `text.len()`.
pub fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let chars: Vec<(usize, char, Gcb)> = text
        .char_indices()
        .map(|(index, ch)| (index, ch, gcb_class(ch)))
        .collect();
    let mut boundaries = vec![0];
    if chars.is_empty() {
        return boundaries;
    }
    // Regional indicators since the last break (GB12/GB13):
    // a break between two RIs happens only after an even count.
    let mut ri_since_break = usize::from(chars[0].2 == Gcb::RegionalIndicator);
    for i in 1..chars.len() {
        let prev = chars[i - 1].2;
        let curr = chars[i].2;
        let no_break = match (prev, curr) {
            // GB3: do not break CR x LF.
            (Gcb::Cr, Gcb::Lf) => true,
            // GB4/GB5: break after/before Control, CR, LF.
            (Gcb::Control | Gcb::Cr | Gcb::Lf, _) => false,
            (_, Gcb::Control | Gcb::Cr | Gcb::Lf) => false,
            // GB6: Hangul L syllable sequences.
            (Gcb::L, Gcb::L | Gcb::V | Gcb::Lv | Gcb::Lvt) => true,
            // GB7: LV/V syllables with V/T.
            (Gcb::Lv | Gcb::V, Gcb::V | Gcb::T) => true,
            // GB8: LVT/T syllables with T.
            (Gcb::Lvt | Gcb::T, Gcb::T) => true,
            // GB9: do not break before Extend or ZWJ.
            (_, Gcb::Extend | Gcb::Zwj) => true,
            // GB9a: do not break before SpacingMark.
            (_, Gcb::SpacingMark) => true,
            // GB9b: do not break after Prepend.
            (Gcb::Prepend, _) => true,
            // GB11: emoji ZWJ sequence — ExtPict Extend* ZWJ x ExtPict.
            (Gcb::Zwj, _) if is_extended_pictographic(chars[i].1) => {
                let mut j = i - 1;
                let mut found = false;
                while j > 0 {
                    j -= 1;
                    if chars[j].2 == Gcb::Extend {
                        continue;
                    }
                    found = is_extended_pictographic(chars[j].1);
                    break;
                }
                found
            }
            // GB12/GB13: regional-indicator pairs.
            (Gcb::RegionalIndicator, Gcb::RegionalIndicator) => ri_since_break % 2 == 1,
            _ => false,
        };
        if !no_break {
            boundaries.push(chars[i].0);
            ri_since_break = 0;
        }
        if curr == Gcb::RegionalIndicator {
            ri_since_break += 1;
        }
    }
    boundaries.push(text.len());
    boundaries
}

/// First grapheme boundary strictly after `offset` (clamped
/// down to a char boundary first); `text.len()` at the end.
pub fn next_grapheme_boundary(text: &str, offset: usize) -> usize {
    let clamped = clamp_to_boundary(text, offset);
    for boundary in grapheme_boundaries(text) {
        if boundary > clamped {
            return boundary;
        }
    }
    text.len()
}

/// Last grapheme boundary strictly before `offset` (clamped
/// down to a char boundary first); 0 at the start.
pub fn prev_grapheme_boundary(text: &str, offset: usize) -> usize {
    let clamped = clamp_to_boundary(text, offset);
    let mut result = 0;
    for boundary in grapheme_boundaries(text) {
        if boundary >= clamped {
            break;
        }
        result = boundary;
    }
    result
}
