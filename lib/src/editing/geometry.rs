//! Text geometry derived exclusively from `TextLayout`:
//! insertion positions by UTF-8 offset, hit-testing by
//! nearest boundary, and selection rectangles.
//!
//! Positions come from the glyphs positioned by the
//! typography engine (real advances with kerning and letter
//! spacing, never bitmap width or averages). If two
//! offsets share a coordinate (scalars with no
//! distinguishable advance, e.g. combining marks), the tie-break in
//! hit-testing is deterministic: the smaller offset wins when
//! searching by distance, and the larger on equal distance
//! when resolving the cursor after the last scalar — the
//! cursor→x→offset correspondence is exact whenever the
//! positions are distinguishable.

use crate::typography::{FontManager, FontManagerError, LayoutConfig, TextWrap};

/// Geometry of a single line (the editable field is single-line).
#[derive(Debug, Clone, PartialEq)]
pub struct TextGeometry {
    /// `(byte_offset, x_logical)` per insertion boundary.
    positions: Vec<(usize, f32)>,
    /// Total width of the line in logical pixels.
    width: f32,
    /// Height of the line in logical pixels.
    height: f32,
}

impl TextGeometry {
    /// Empty: a single position `(0, 0)`.
    pub fn empty() -> Self {
        Self {
            positions: vec![(0, 0.0)],
            width: 0.0,
            height: 0.0,
        }
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    /// Insertion positions `(byte_offset, x)`, in order.
    pub fn positions(&self) -> &[(usize, f32)] {
        &self.positions
    }

    /// Logical cursor X for a valid UTF-8 offset.
    /// Offsets with no exact position fall back to the preceding boundary;
    /// beyond the end, to the total width.
    pub fn cursor_x(&self, byte_offset: usize) -> f32 {
        let mut best = self.positions.first().map(|p| p.1).unwrap_or(0.0);
        for &(offset, x) in &self.positions {
            if offset <= byte_offset {
                best = x;
            } else {
                break;
            }
        }
        if byte_offset >= self.positions.last().map(|p| p.0).unwrap_or(0) {
            self.width.max(best)
        } else {
            best
        }
    }

    /// Insertion offset nearest to `x` (tie-break: smaller offset).
    pub fn hit_test(&self, x: f32) -> usize {
        let mut best_offset = 0usize;
        let mut best_distance = f32::INFINITY;
        for &(offset, pos_x) in &self.positions {
            let distance = (pos_x - x).abs();
            if distance < best_distance {
                best_distance = distance;
                best_offset = offset;
            }
        }
        best_offset
    }

    /// Horizontal range `[start_x, end_x)` of a selection
    /// by offsets (already ordered by the caller).
    pub fn selection_rect(&self, start: usize, end: usize) -> (f32, f32) {
        (self.cursor_x(start), self.cursor_x(end))
    }
}

/// Lays out `text` with the typography engine (one line, no
/// wrapping at logical density 1) and extracts its geometry.
/// This is exactly the configuration used by `Layout::measure`.
pub fn layout_geometry(
    fonts: &FontManager,
    family: &crate::FontFamily,
    text: &str,
    style: &crate::TextStyle,
) -> Result<TextGeometry, FontManagerError> {
    let config = LayoutConfig::new().density(1.0).wrap(TextWrap::None);
    let managed = fonts.layout(family, text, style, &config)?;
    Ok(geometry_from_layout(&managed.layout))
}

/// Extracts the geometry of the first line from a
/// `TextLayout` result (the remaining lines do not apply to single-line fields).
pub fn geometry_from_layout(layout: &crate::typography::LayoutResult) -> TextGeometry {
    let Some(line) = layout.lines.first() else {
        return TextGeometry::empty();
    };
    let mut positions: Vec<(usize, f32)> = line
        .glyphs
        .iter()
        .map(|glyph| (glyph.byte_index, glyph.x))
        .collect();
    let end_byte = line
        .glyphs
        .last()
        .map(|glyph| glyph.byte_index + glyph.character.len_utf8())
        .unwrap_or(0);
    positions.push((end_byte, line.width));
    TextGeometry {
        positions,
        width: line.width,
        height: line.height,
    }
}

/// Multiline text geometry: already-composed lines
/// (one `TextGeometry` per logical line, with no wrapping) with
/// their starting byte offsets within the full
/// buffer. It provides cursor by offset, hit-testing by
/// point, and per-line selection rectangles (06E).
#[derive(Debug, Clone, PartialEq)]
pub struct MultilineTextGeometry {
    lines: Vec<TextGeometry>,
    line_starts: Vec<usize>,
    line_height: f32,
    width: f32,
}

impl MultilineTextGeometry {
    /// Builds from per-line geometries and their starting
    /// offsets. `line_starts.len()` must equal the number
    /// of lines; an empty list is equivalent to one empty line.
    pub fn new(
        lines: Vec<TextGeometry>,
        line_starts: Vec<usize>,
        line_height: f32,
        width: f32,
    ) -> Self {
        debug_assert_eq!(lines.len(), line_starts.len());
        let (lines, line_starts) = if lines.is_empty() {
            (vec![TextGeometry::empty()], vec![0])
        } else {
            (lines, line_starts)
        };
        Self {
            lines,
            line_starts,
            line_height: line_height.max(1.0),
            width,
        }
    }

    /// Geometry from a multiline `LayoutResult` of a
    /// single text block (per-line offsets are
    /// derived from the glyphs: start = byte of the line's first glyph,
    /// or the end of the previous line if it is empty).
    pub fn from_layout_result(layout: &crate::typography::LayoutResult, text: &str) -> Self {
        if layout.lines.is_empty() {
            return Self::new(vec![TextGeometry::empty()], vec![0], 1.0, 0.0);
        }
        let mut lines = Vec::with_capacity(layout.lines.len());
        let mut starts = Vec::with_capacity(layout.lines.len());
        let mut cursor = 0usize;
        for line in &layout.lines {
            let start = line.glyphs.first().map(|g| g.byte_index).unwrap_or(cursor);
            starts.push(start);
            // Normalize this line's positions to line-local
            // byte offsets (TYP-08): `geometry_from_layout`
            // stores absolute offsets, while
            // `cursor_position`/`offset_at` subtract the line
            // start before consulting per-line geometry.
            let mut local = geometry_from_layout(&crate::typography::LayoutResult {
                lines: vec![line.clone()],
                ..layout.clone()
            });
            local.positions = local
                .positions
                .iter()
                .map(|&(offset, x)| (offset.saturating_sub(start), x))
                .collect();
            lines.push(local);
            cursor = line
                .glyphs
                .last()
                .map(|g| g.byte_index + g.character.len_utf8())
                .unwrap_or(start);
            // Skip the line break between logical lines.
            if text
                .get(cursor..)
                .is_some_and(|rest| rest.starts_with("\r\n"))
            {
                cursor += 2;
            } else if text
                .get(cursor..)
                .is_some_and(|rest| rest.starts_with('\n'))
            {
                cursor += 1;
            }
        }
        Self::new(lines, starts, layout.line_height, layout.width)
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line_height(&self) -> f32 {
        self.line_height
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.line_height * self.lines.len() as f32
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.line_starts.get(line).copied().unwrap_or(0)
    }

    pub fn line_geometry(&self, line: usize) -> Option<&TextGeometry> {
        self.lines.get(line)
    }

    /// Line containing `byte_offset` (the last one if the
    /// offset is at the final line break or beyond).
    pub fn line_of(&self, byte_offset: usize) -> usize {
        let mut line = 0;
        for (index, &start) in self.line_starts.iter().enumerate() {
            if start <= byte_offset {
                line = index;
            } else {
                break;
            }
        }
        line
    }

    /// Logical `(x, y)` position of the cursor for an offset:
    /// `y` is the top edge of its line.
    pub fn cursor_position(&self, byte_offset: usize) -> (f32, f32) {
        let line = self.line_of(byte_offset);
        let local = byte_offset.saturating_sub(self.line_starts[line]);
        let x = self.lines[line].cursor_x(local);
        (x, line as f32 * self.line_height)
    }

    /// Insertion offset nearest to the logical `(x, y)`
    /// point (same tie-break rule as `hit_test`).
    pub fn offset_at(&self, x: f32, y: f32) -> usize {
        let line =
            ((y / self.line_height).floor() as i64).clamp(0, self.lines.len() as i64 - 1) as usize;
        self.line_starts[line] + self.lines[line].hit_test(x)
    }

    /// Rectangles `(x, y, width, height)` of the selection
    /// `[start, end)` per line, with no zero-width segments
    /// except the collapsed cursor (a rect of width 0).
    pub fn selection_rects(&self, start: usize, end: usize) -> Vec<(f32, f32, f32, f32)> {
        let (lo, hi) = (start.min(end), start.max(end));
        let first = self.line_of(lo);
        let last = self.line_of(hi);
        let mut rects = Vec::new();
        for line in first..=last {
            let line_start = self.line_starts[line];
            let geo = &self.lines[line];
            let seg_lo = lo.saturating_sub(line_start);
            let seg_hi = hi.saturating_sub(line_start);
            let x0 = geo.cursor_x(seg_lo);
            let x1 = geo.cursor_x(seg_hi);
            let y = line as f32 * self.line_height;
            rects.push((x0, y, (x1 - x0).max(0.0), self.line_height));
        }
        rects
    }
}
