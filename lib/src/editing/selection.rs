//! Text selection: anchor and focus as UTF-8 offsets.
//!
//! Note the vocabulary: a selection's `focus` is the
//! active end (where the cursor is), unrelated to the
//! runtime's Focus Manager. Direction is preserved:
//! `anchor > focus` is a backward selection.

/// Selection by byte offsets (character boundaries).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextSelection {
    anchor: usize,
    focus: usize,
}

impl TextSelection {
    /// Selection constructed without validation (the controller
    /// validates it against its buffer before accepting it).
    pub fn new(anchor: usize, focus: usize) -> Self {
        Self { anchor, focus }
    }

    /// Collapsed cursor at `offset`.
    pub fn collapsed(offset: usize) -> Self {
        Self {
            anchor: offset,
            focus: offset,
        }
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// Active end (the cursor).
    pub fn focus(&self) -> usize {
        self.focus
    }

    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }

    /// Ordered start (minimum in bytes).
    pub fn start(&self) -> usize {
        self.anchor.min(self.focus)
    }

    /// Ordered end (maximum in bytes).
    pub fn end(&self) -> usize {
        self.anchor.max(self.focus)
    }

    /// Selected length in bytes (0 if collapsed).
    pub fn len_bytes(&self) -> usize {
        self.end() - self.start()
    }

    /// Select an entire buffer of `len_bytes` bytes.
    pub fn select_all(len_bytes: usize) -> Self {
        Self {
            anchor: 0,
            focus: len_bytes,
        }
    }
}
