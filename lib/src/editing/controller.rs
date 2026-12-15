//! Controlador de edición: buffer UTF-8 + selección, sin
//! dependencias de Engine, hosts ni FFI.
//!
//! Todas las operaciones devuelven si hubo cambio efectivo
//! (`bool`) o un error explícito sin mutar nada. Los offsets
//! de la API pública son en **bytes** y deben ser fronteras;
//! las variantes `*_clamped` ajustan a la frontera anterior
//! (política documentada) para consumidores de puntero.

use std::fmt;

use super::selection::TextSelection;
use super::unicode::clamp_to_boundary;

/// Error de una operación de edición o conversión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// Offset fuera del buffer (bytes).
    InvalidOffset { offset: usize },
    /// Offset dentro del buffer pero no en una frontera UTF-8.
    NotCharBoundary { offset: usize },
    /// Offset UTF-16 más allá del final.
    InvalidUtf16Offset { offset: usize, len_utf16: usize },
    /// Offset UTF-16 dentro de un par sustituto.
    SurrogateSplit {
        utf16_offset: usize,
        byte_offset: usize,
    },
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOffset { offset } => write!(f, "offset fuera del texto: {offset}"),
            Self::NotCharBoundary { offset } => {
                write!(f, "el offset {offset} no es una frontera UTF-8")
            }
            Self::InvalidUtf16Offset { offset, len_utf16 } => write!(
                f,
                "offset UTF-16 {offset} fuera de rango (longitud {len_utf16})"
            ),
            Self::SurrogateSplit {
                utf16_offset,
                byte_offset,
            } => write!(
                f,
                "offset UTF-16 {utf16_offset} dentro de un par sustituto (byte {byte_offset})"
            ),
        }
    }
}

impl std::error::Error for EditError {}

/// Comando de edición independiente de plataforma (sin texto).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditCommand {
    Backspace,
    Delete,
    InsertNewline,
    MoveLeft,
    MoveRight,
    MoveStart,
    MoveEnd,
    MoveUp,
    MoveDown,
    SelectAll,
    ExtendSelectionLeft,
    ExtendSelectionRight,
    ExtendSelectionStart,
    ExtendSelectionEnd,
    ExtendSelectionUp,
    ExtendSelectionDown,
}

/// Host-provided text clipboard (WIN-01): the single
/// clipboard contract for every platform. Hosts register
/// an implementation through the Runtime service registry
/// (`ClipboardService`); the Runtime resolves Ctrl+C/X/V
/// against the focused editor centrally, so editing
/// behavior never lives in a host. Without a registered
/// provider the chords are inert (the historical behavior
/// on hosts without clipboard support).
pub trait Clipboard: Send + Sync {
    /// Replaces the clipboard text. Failures are silent:
    /// the clipboard is best-effort by platform contract.
    fn set_text(&self, text: &str);
    /// Current clipboard text, if it holds text in a
    /// format the host can read. Implementations bound
    /// the returned size.
    fn get_text(&self) -> Option<String>;
}

/// Service-registry wrapper for a `Clipboard` provider
/// (trait objects cannot key the registry directly).
pub struct ClipboardService(pub std::sync::Arc<dyn Clipboard>);

/// Upper bound applied to pasted text before it reaches
/// an editor (bytes; truncated on a char boundary).
pub const MAX_PASTE_BYTES: usize = 262_144;

/// Evento de edición dirigido a un editor enfocado: texto
/// producido por un mecanismo de entrada o un comando.
/// El texto confirmado y los comandos van separados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditEvent {
    Text(String),
    Command(EditCommand),
    /// IME commit (replaces any composing region).
    ImeCommit {
        text: String,
        new_cursor_position: i32,
    },
    /// IME composing text update.
    ImeSetComposing {
        text: String,
        new_cursor_position: i32,
    },
    /// IME composing region set by UTF-16 offsets.
    ImeSetComposingRegion {
        start_utf16: usize,
        end_utf16: usize,
    },
    ImeFinishComposing,
    ImeCancelComposing,
    ImeSetSelection {
        start_utf16: usize,
        end_utf16: usize,
    },
    ImeDeleteSurrounding {
        before_utf16: usize,
        after_utf16: usize,
    },
    ImeDeleteSurroundingCodePoints {
        before: usize,
        after: usize,
    },
}

/// Editor de texto por valores escalares Unicode.
///
/// Complejidad: operaciones que desplazan el buffer son
/// O(n) en bytes (`String` contigua); sin Rope ni gap buffer
/// hasta que un consumidor lo justifique con mediciones.
///
/// Composición IME (8.7.5): rango en bytes sobre fronteras
/// UTF-8, propiedad exclusiva de este controlador. El texto
/// confirmado sustituye la composición previa; `finish`
/// conserva el texto y solo limpia el rango.
#[derive(Debug, Clone, Default)]
pub struct TextEditingController {
    text: String,
    selection: TextSelection,
    composing: Option<std::ops::Range<usize>>,
}

impl TextEditingController {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            selection: TextSelection::collapsed(0),
            composing: None,
        }
    }

    pub fn with_text(text: impl Into<String>) -> Self {
        let text = text.into();
        let end = text.len();
        Self {
            text,
            selection: TextSelection::collapsed(end),
            composing: None,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len_bytes(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn selection(&self) -> TextSelection {
        self.selection
    }

    /// Cursor activo en bytes (extremo `focus` de la selección).
    pub fn cursor(&self) -> usize {
        self.selection.focus()
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection.start()..self.selection.end()]
    }

    /// Rango en composición (bytes, fronteras UTF-8), si lo hay.
    pub fn composing_range(&self) -> Option<std::ops::Range<usize>> {
        self.composing.clone()
    }

    pub fn has_composing(&self) -> bool {
        self.composing.is_some()
    }

    /// Texto actualmente en composición.
    pub fn composing_text(&self) -> Option<&str> {
        self.composing.as_ref().map(|r| &self.text[r.start..r.end])
    }

    fn validate(&self, offset: usize) -> Result<(), EditError> {
        if offset > self.text.len() {
            return Err(EditError::InvalidOffset { offset });
        }
        if !self.text.is_char_boundary(offset) {
            return Err(EditError::NotCharBoundary { offset });
        }
        Ok(())
    }

    /// Fija el cursor (colapsando la selección). Error sin
    /// mutar si el offset no es frontera válida.
    pub fn set_cursor(&mut self, offset: usize) -> Result<bool, EditError> {
        self.validate(offset)?;
        let next = TextSelection::collapsed(offset);
        let changed = self.selection != next;
        self.selection = next;
        Ok(changed)
    }

    /// Como `set_cursor`, ajustando a la frontera anterior.
    pub fn set_cursor_clamped(&mut self, offset: usize) -> bool {
        let clamped = clamp_to_boundary(&self.text, offset);
        let next = TextSelection::collapsed(clamped);
        let changed = self.selection != next;
        self.selection = next;
        changed
    }

    /// Fija la selección completa (anchor, focus). Error sin
    /// mutar si alguna posición es inválida.
    pub fn set_selection(&mut self, anchor: usize, focus: usize) -> Result<bool, EditError> {
        self.validate(anchor)?;
        self.validate(focus)?;
        let next = TextSelection::new(anchor, focus);
        let changed = self.selection != next;
        self.selection = next;
        Ok(changed)
    }

    /// Sustituye el buffer entero; el cursor queda al final.
    /// Mismo contenido ⇒ sin cambio (la selección se conserva).
    pub fn set_text(&mut self, text: impl Into<String>) -> bool {
        let text = text.into();
        if text == self.text {
            return false;
        }
        let end = text.len();
        self.text = text;
        self.selection = TextSelection::collapsed(end);
        self.composing = None;
        true
    }

    /// Inserta `insert` sustituyendo la selección actual.
    pub fn insert_text(&mut self, insert: &str) -> bool {
        self.replace_selection(insert)
    }

    /// Sustituye la selección por `replacement`.
    pub fn replace_selection(&mut self, replacement: &str) -> bool {
        let start = self.selection.start();
        let end = self.selection.end();
        if replacement.is_empty() && start == end {
            return false;
        }
        self.text.replace_range(start..end, replacement);
        self.selection = TextSelection::collapsed(start + replacement.len());
        // Cualquier edición directa invalida una composición previa
        // (el IME debe reiniciarla explícitamente).
        self.composing = None;
        true
    }

    /// Borra la selección si existe; si no, el escalar anterior al cursor.
    /// Inserts a line break at the selection (multiline
    /// consumers; single-line fields ignore the command).
    pub fn insert_newline(&mut self) -> bool {
        self.replace_selection("\n")
    }

    pub fn delete_backward(&mut self) -> bool {
        if !self.selection.is_collapsed() {
            return self.replace_selection("");
        }
        let cursor = self.selection.focus();
        let Some(prev) = prev_boundary(&self.text, cursor) else {
            return false;
        };
        self.text.replace_range(prev..cursor, "");
        self.selection = TextSelection::collapsed(prev);
        self.composing = None;
        true
    }

    /// Borra la selección si existe; si no, el escalar tras el cursor.
    pub fn delete_forward(&mut self) -> bool {
        if !self.selection.is_collapsed() {
            return self.replace_selection("");
        }
        let cursor = self.selection.focus();
        if cursor >= self.text.len() {
            return false;
        }
        let next = next_boundary(&self.text, cursor);
        self.text.replace_range(cursor..next, "");
        self.composing = None;
        true
    }

    /// Izquierda: con selección, colapsa a su inicio; si no,
    /// un escalar atrás (sin efecto en el inicio).
    pub fn move_left(&mut self) -> bool {
        if !self.selection.is_collapsed() {
            self.selection = TextSelection::collapsed(self.selection.start());
            return true;
        }
        let cursor = self.selection.focus();
        match prev_boundary(&self.text, cursor) {
            Some(prev) => {
                self.selection = TextSelection::collapsed(prev);
                true
            }
            None => false,
        }
    }

    /// Derecha: con selección, colapsa a su final; si no, un escalar adelante.
    pub fn move_right(&mut self) -> bool {
        if !self.selection.is_collapsed() {
            self.selection = TextSelection::collapsed(self.selection.end());
            return true;
        }
        let cursor = self.selection.focus();
        if cursor >= self.text.len() {
            return false;
        }
        self.selection = TextSelection::collapsed(next_boundary(&self.text, cursor));
        true
    }

    /// Byte offset of the start of the line containing
    /// `offset` (clamped to a char boundary first).
    pub fn line_start_of(&self, offset: usize) -> usize {
        let offset = clamp_to_boundary(&self.text, offset);
        line_start(&self.text, offset)
    }

    /// Byte offset of the end of the line containing
    /// `offset`, excluding the newline (and a CR before it).
    pub fn line_end_of(&self, offset: usize) -> usize {
        let offset = clamp_to_boundary(&self.text, offset);
        line_end(&self.text, offset)
    }

    /// Moves the cursor to the same scalar column on the
    /// previous line. On the first line, moves to its start.
    pub fn move_up(&mut self) -> bool {
        let focus = self.selection.focus();
        let target = target_line_offset(&self.text, focus, LineDirection::Up);
        let next = TextSelection::collapsed(target);
        let changed = self.selection != next;
        self.selection = next;
        changed
    }

    /// Moves the cursor to the same scalar column on the
    /// next line. On the last line, moves to its end.
    pub fn move_down(&mut self) -> bool {
        let focus = self.selection.focus();
        let target = target_line_offset(&self.text, focus, LineDirection::Down);
        let next = TextSelection::collapsed(target);
        let changed = self.selection != next;
        self.selection = next;
        changed
    }

    /// Extends the selection focus to the same scalar
    /// column on the previous line (anchor preserved).
    pub fn extend_selection_up(&mut self) -> bool {
        let focus = self.selection.focus();
        let target = target_line_offset(&self.text, focus, LineDirection::Up);
        let anchor = self.selection.anchor();
        if target == focus {
            return false;
        }
        self.set_selection(anchor, target).unwrap_or(false)
    }

    /// Extends the selection focus to the same scalar
    /// column on the next line (anchor preserved).
    pub fn extend_selection_down(&mut self) -> bool {
        let focus = self.selection.focus();
        let target = target_line_offset(&self.text, focus, LineDirection::Down);
        let anchor = self.selection.anchor();
        if target == focus {
            return false;
        }
        self.set_selection(anchor, target).unwrap_or(false)
    }

    pub fn move_start(&mut self) -> bool {
        let next = TextSelection::collapsed(0);
        let changed = self.selection != next;
        self.selection = next;
        changed
    }

    pub fn move_end(&mut self) -> bool {
        let next = TextSelection::collapsed(self.text.len());
        let changed = self.selection != next;
        self.selection = next;
        changed
    }

    /// Extiende la selección un escalar hacia la izquierda
    /// (mueve el extremo `focus`, conserva el `anchor`).
    pub fn extend_selection_left(&mut self) -> bool {
        let focus = self.selection.focus();
        match prev_boundary(&self.text, focus) {
            Some(prev) => self
                .set_selection(self.selection.anchor(), prev)
                .unwrap_or(false),
            None => false,
        }
    }

    /// Extiende la selección un escalar hacia la derecha.
    pub fn extend_selection_right(&mut self) -> bool {
        let focus = self.selection.focus();
        if focus >= self.text.len() {
            return false;
        }
        let next = next_boundary(&self.text, focus);
        self.set_selection(self.selection.anchor(), next)
            .unwrap_or(false)
    }

    /// Extiende la selección hasta el inicio del buffer
    /// (mueve el extremo `focus` a 0, conserva el `anchor`).
    pub fn extend_selection_start(&mut self) -> bool {
        let anchor = self.selection.anchor();
        if self.selection.focus() == 0 {
            return false;
        }
        self.set_selection(anchor, 0).unwrap_or(false)
    }

    /// Extiende la selección hasta el final del buffer
    /// (mueve el extremo `focus` al final, conserva el `anchor`).
    pub fn extend_selection_end(&mut self) -> bool {
        let anchor = self.selection.anchor();
        if self.selection.focus() >= self.text.len() {
            return false;
        }
        let end = self.text.len();
        self.set_selection(anchor, end).unwrap_or(false)
    }

    pub fn select_all(&mut self) -> bool {
        let next = TextSelection::select_all(self.text.len());
        let changed = self.selection != next;
        self.selection = next;
        changed
    }

    pub fn clear(&mut self) -> bool {
        if self.text.is_empty() && self.selection.is_collapsed() && self.composing.is_none() {
            return false;
        }
        self.text.clear();
        self.selection = TextSelection::collapsed(0);
        self.composing = None;
        true
    }

    // --- Composición IME (UTF-8 interno, offsets UTF-16 en la API de puente) ---

    /// Finaliza la composición conservando el texto ya escrito.
    pub fn finish_composing_text(&mut self) -> bool {
        if self.composing.is_none() {
            return false;
        }
        self.composing = None;
        true
    }

    /// Elimina el texto en composición (cancelación). La selección
    /// queda colapsada donde empezaba la composición.
    pub fn cancel_composing_text(&mut self) -> bool {
        let Some(range) = self.composing.clone() else {
            return false;
        };
        self.text.replace_range(range.start..range.end, "");
        self.selection = TextSelection::collapsed(range.start);
        self.composing = None;
        true
    }

    /// Sets/replaces the composing text.
    /// `new_cursor_position` follows Android semantics: positive
    /// counts back from the end of the inserted text; zero or
    /// negative counts from its start. Replaces any previous
    /// composition, or the selection when there is none.
    pub fn set_composing_text(&mut self, text: &str, new_cursor_position: i32) -> bool {
        let (start, end) = match &self.composing {
            Some(r) => (r.start, r.end),
            None => (self.selection.start(), self.selection.end()),
        };
        self.text.replace_range(start..end, text);
        let new_end = start + text.len();
        let cursor = cursor_from_android_position(start, new_end, new_cursor_position, &self.text);
        self.selection = TextSelection::collapsed(cursor);
        if text.is_empty() {
            self.composing = None;
        } else {
            self.composing = Some(start..new_end);
        }
        true
    }

    /// Marca como composición un rango dado en offsets UTF-16.
    /// Si el rango es inválido o vacío, limpia la composición.
    pub fn set_composing_region_utf16(
        &mut self,
        start_utf16: usize,
        end_utf16: usize,
    ) -> Result<bool, EditError> {
        let start = super::unicode::utf16_offset_to_utf8(&self.text, start_utf16)?;
        let end = super::unicode::utf16_offset_to_utf8(&self.text, end_utf16)?;
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let next = if start == end { None } else { Some(start..end) };
        let changed = self.composing != next;
        self.composing = next;
        Ok(changed)
    }

    /// Confirmación de texto (IME). Si hay composición activa, la
    /// reemplaza por `text` (sin duplicar). Si no, reemplaza la
    /// selección. `new_cursor_position` usa la semántica Android.
    pub fn commit_text(&mut self, text: &str, new_cursor_position: i32) -> bool {
        let (start, end) = match &self.composing {
            Some(r) => (r.start, r.end),
            None => (self.selection.start(), self.selection.end()),
        };
        // No-op: nada que reemplazar y nada que insertar.
        if text.is_empty() && start == end && self.composing.is_none() {
            return false;
        }
        self.text.replace_range(start..end, text);
        let new_end = start + text.len();
        let cursor = cursor_from_android_position(start, new_end, new_cursor_position, &self.text);
        self.selection = TextSelection::collapsed(cursor);
        self.composing = None;
        true
    }

    /// Borra alrededor de la selección por unidades UTF-16.
    /// Semántica Android: elimina beforeLength antes del inicio de la
    /// selección y afterLength después del final de la selección,
    /// SIN eliminar la selección en sí. No divide pares sustitutos.
    pub fn delete_surrounding_text_utf16(
        &mut self,
        before_utf16: usize,
        after_utf16: usize,
    ) -> bool {
        let sel_start = self.selection.start();
        let sel_end = self.selection.end();
        let start = back_utf16_units(&self.text, sel_start, before_utf16);
        let end = forward_utf16_units(&self.text, sel_end, after_utf16);
        if start == sel_start && end == sel_end {
            return false;
        }
        let mut new =
            String::with_capacity(self.text.len() - (sel_start - start) - (end - sel_end));
        new.push_str(&self.text[..start]);
        new.push_str(&self.text[sel_start..sel_end]);
        new.push_str(&self.text[end..]);
        self.text = new;
        self.selection = TextSelection::new(start, start + (sel_end - sel_start));
        self.composing = None;
        true
    }

    /// Borra alrededor de la selección por code points (escalares),
    /// excluyendo la selección misma (semántica Android).
    pub fn delete_surrounding_text_in_code_points(&mut self, before: usize, after: usize) -> bool {
        let sel_start = self.selection.start();
        let sel_end = self.selection.end();
        let mut start = sel_start;
        for _ in 0..before {
            match prev_scalar_boundary(&self.text, start) {
                Some(p) => start = p,
                None => break,
            }
        }
        let mut end = sel_end;
        for _ in 0..after {
            if end >= self.text.len() {
                break;
            }
            end = next_scalar_boundary(&self.text, end);
        }
        if start == sel_start && end == sel_end {
            return false;
        }
        let mut new =
            String::with_capacity(self.text.len() - (sel_start - start) - (end - sel_end));
        new.push_str(&self.text[..start]);
        new.push_str(&self.text[sel_start..sel_end]);
        new.push_str(&self.text[end..]);
        self.text = new;
        self.selection = TextSelection::new(start, start + (sel_end - sel_start));
        self.composing = None;
        true
    }

    /// Selección en unidades UTF-16.
    pub fn selection_utf16(&self) -> (usize, usize) {
        let a =
            super::unicode::utf8_offset_to_utf16(&self.text, self.selection.anchor()).unwrap_or(0);
        let f =
            super::unicode::utf8_offset_to_utf16(&self.text, self.selection.focus()).unwrap_or(0);
        (a, f)
    }

    /// Selección/cursor en bytes, ajustando a fronteras.
    pub fn set_selection_utf16(
        &mut self,
        start_utf16: usize,
        end_utf16: usize,
    ) -> Result<bool, EditError> {
        let start = super::unicode::utf16_offset_to_utf8(&self.text, start_utf16)?;
        let end = super::unicode::utf16_offset_to_utf8(&self.text, end_utf16)?;
        // API IME entrega (start,end) como selección; conservamos
        // dirección hacia delante (anchor=start, focus=end).
        let next = TextSelection::new(start, end);
        let changed = self.selection != next;
        self.selection = next;
        Ok(changed)
    }

    pub fn cursor_utf16(&self) -> usize {
        super::unicode::utf8_offset_to_utf16(&self.text, self.selection.focus()).unwrap_or(0)
    }

    pub fn len_utf16(&self) -> usize {
        super::unicode::utf16_len(&self.text)
    }
}

/// Grapheme-cluster boundaries for ordinary cursor movement
/// and deletion (UAX #29, M06.5): combining marks, emoji ZWJ
/// sequences and regional-indicator pairs move as one unit.
/// Scalar helpers above remain for code-point/UTF-16 protocol
/// paths (IME `deleteSurroundingTextInCodePoints`, selection
/// synchronization), where scalar accuracy is the contract.
fn prev_boundary(text: &str, offset: usize) -> Option<usize> {
    if offset == 0 {
        return None;
    }
    Some(super::unicode::prev_grapheme_boundary(text, offset))
}

fn next_boundary(text: &str, offset: usize) -> usize {
    super::unicode::next_grapheme_boundary(text, offset)
}

fn cursor_from_android_position(
    start: usize,
    new_end: usize,
    new_cursor_position: i32,
    text: &str,
) -> usize {
    // Android: if > 0, relative to the end of the text - 1 (1 => just after inserted text).
    // if <= 0, relative to the start of the text (0 => start, -1 => one UTF-16 unit before start).
    if new_cursor_position > 0 {
        let rel = (new_cursor_position - 1) as usize;
        advance_utf16_units(text, new_end, rel)
    } else {
        let back = i64::from(-new_cursor_position) as usize;
        back_utf16_units(text, start, back)
    }
}

fn back_utf16_units(text: &str, from: usize, units: usize) -> usize {
    let mut pos = from.min(text.len());
    let mut remaining = units;
    while remaining > 0 {
        let Some(prev) = prev_scalar_boundary(text, pos) else {
            break;
        };
        let ch = text[prev..pos].chars().next().unwrap();
        let w = ch.len_utf16();
        if w > remaining {
            // Caería dentro de un par sustituto: ajustar al borde del escalar.
            break;
        }
        remaining -= w;
        pos = prev;
    }
    pos
}

fn forward_utf16_units(text: &str, from: usize, units: usize) -> usize {
    let mut pos = from.min(text.len());
    let mut remaining = units;
    while remaining > 0 {
        if pos >= text.len() {
            break;
        }
        let next = next_scalar_boundary(text, pos);
        let ch = text[pos..next].chars().next().unwrap();
        let w = ch.len_utf16();
        if w > remaining {
            break;
        }
        remaining -= w;
        pos = next;
    }
    pos
}

#[derive(Clone, Copy)]
enum LineDirection {
    Up,
    Down,
}

/// Start byte of the line containing `offset`.
fn line_start(text: &str, offset: usize) -> usize {
    match text[..offset].rfind('\n') {
        Some(index) => index + 1,
        None => 0,
    }
}

/// End byte of the line containing `offset`, excluding the
/// newline and a CR immediately before it (`\r\n`).
fn line_end(text: &str, offset: usize) -> usize {
    match text[offset..].find('\n') {
        Some(rel) => {
            let end = offset + rel;
            if end > offset && text.as_bytes()[end - 1] == b'\r' {
                end - 1
            } else {
                end
            }
        }
        None => text.len(),
    }
}

/// Byte offset at scalar `column` within the line that
/// starts at `start`, bounded by `limit` (line end).
fn offset_at_column(text: &str, start: usize, limit: usize, column: usize) -> usize {
    for (seen, (index, _)) in text[start..limit].char_indices().enumerate() {
        if seen == column {
            return start + index;
        }
    }
    limit
}

/// Same-column target offset one line up/down from
/// `offset`; at the boundary lines, the line start (up)
/// or line end (down) of the current line.
fn target_line_offset(text: &str, offset: usize, direction: LineDirection) -> usize {
    let offset = clamp_to_boundary(text, offset);
    let start = line_start(text, offset);
    let column = text[start..offset].chars().count();
    match direction {
        LineDirection::Up => {
            if start == 0 {
                return 0;
            }
            // Previous line: ends just before the newline.
            let prev_end = line_end(text, start - 1);
            let prev_start = line_start(text, prev_end);
            offset_at_column(text, prev_start, prev_end, column)
        }
        LineDirection::Down => {
            let end = line_end(text, offset);
            if end >= text.len() {
                return end;
            }
            // Skip the line terminator (LF or CRLF).
            let mut next = end;
            if text.as_bytes()[next] == b'\r' {
                next += 1;
            }
            if next < text.len() && text.as_bytes()[next] == b'\n' {
                next += 1;
            }
            let next_end = line_end(text, next);
            offset_at_column(text, next, next_end, column)
        }
    }
}

fn advance_utf16_units(text: &str, from: usize, units: usize) -> usize {
    forward_utf16_units(text, from, units)
}

fn prev_scalar_boundary(text: &str, offset: usize) -> Option<usize> {
    if offset == 0 {
        return None;
    }
    // El escalar anterior termina en `offset`: su inicio es el
    // mayor índice de char_indices < offset.
    text[..offset.min(text.len())]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
}

fn next_scalar_boundary(text: &str, offset: usize) -> usize {
    match text[offset.min(text.len())..].chars().next() {
        Some(ch) => offset + ch.len_utf8(),
        None => text.len(),
    }
}
