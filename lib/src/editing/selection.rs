//! Selección de texto: ancla y foco en offsets UTF-8.
//!
//! Ojo con el vocabulario: el `focus` de una selección es el
//! extremo activo (donde está el cursor), sin relación con el
//! Focus Manager del runtime. La dirección se conserva:
//! `anchor > focus` es una selección hacia atrás.

/// Selección por offsets en bytes (fronteras de carácter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextSelection {
    anchor: usize,
    focus: usize,
}

impl TextSelection {
    /// Selección construida sin validar (el controlador la
    /// valida contra su buffer antes de aceptarla).
    pub fn new(anchor: usize, focus: usize) -> Self {
        Self { anchor, focus }
    }

    /// Cursor colapsado en `offset`.
    pub fn collapsed(offset: usize) -> Self {
        Self {
            anchor: offset,
            focus: offset,
        }
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// Extremo activo (el cursor).
    pub fn focus(&self) -> usize {
        self.focus
    }

    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }

    /// Inicio ordenado (mínimo en bytes).
    pub fn start(&self) -> usize {
        self.anchor.min(self.focus)
    }

    /// Final ordenado (máximo en bytes).
    pub fn end(&self) -> usize {
        self.anchor.max(self.focus)
    }

    /// Longitud seleccionada en bytes (0 si está colapsada).
    pub fn len_bytes(&self) -> usize {
        self.end() - self.start()
    }

    /// Seleccionar todo un buffer de `len_bytes` bytes.
    pub fn select_all(len_bytes: usize) -> Self {
        Self {
            anchor: 0,
            focus: len_bytes,
        }
    }
}
