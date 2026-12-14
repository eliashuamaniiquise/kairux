//! Geometría de texto derivada exclusivamente de `TextLayout`:
//! posiciones de inserción por offset UTF-8, hit-testing por
//! frontera más cercana y rectángulos de selección.
//!
//! Las posiciones vienen de los glifos posicionados por el
//! motor tipográfico (avances reales con kerning y letter
//! spacing, nunca ancho de bitmap ni promedios). Si dos
//! offsets comparten coordenada (escalares sin avance
//! distinguible, p. ej. combinantes), el desempate en
//! hit-testing es determinista: gana el menor offset al
//! buscar por distancia y el mayor en igualdad de distancia
//! al resolver el cursor tras el último escalar — la
//! correspondencia cursor→x→offset es exacta siempre que las
//! posiciones sean distinguibles.

use crate::typography::{FontManager, FontManagerError, LayoutConfig, TextWrap};

/// Geometría de una sola línea (el campo editable es de una línea).
#[derive(Debug, Clone, PartialEq)]
pub struct TextGeometry {
    /// `(byte_offset, x_logical)` por frontera de inserción.
    positions: Vec<(usize, f32)>,
    /// Ancho total de la línea en píxeles lógicos.
    width: f32,
    /// Alto de la línea en píxeles lógicos.
    height: f32,
}

impl TextGeometry {
    /// Vacía: una sola posición `(0, 0)`.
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

    /// Posiciones de inserción `(byte_offset, x)` en orden.
    pub fn positions(&self) -> &[(usize, f32)] {
        &self.positions
    }

    /// X lógica del cursor para un offset UTF-8 válido.
    /// Offsets sin posición exacta caen a la frontera anterior;
    /// más allá del final, al ancho total.
    pub fn cursor_x(&self, byte_offset: usize) -> f32 {
        let mut best = self.positions.first().map(|p| p.1).unwrap_or(0.0);
        for &(offset, x) in &self.positions {
            if offset <= byte_offset {
                best = x;
            } else {
                break;
            }
        }
        if byte_offset >= self
            .positions
            .last()
            .map(|p| p.0)
            .unwrap_or(0)
        {
            self.width.max(best)
        } else {
            best
        }
    }

    /// Offset de inserción más cercano a `x` (desempate: menor offset).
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

    /// Rango horizontal `[start_x, end_x)` de una selección
    /// por offsets (ya ordenados por el llamador).
    pub fn selection_rect(&self, start: usize, end: usize) -> (f32, f32) {
        (self.cursor_x(start), self.cursor_x(end))
    }
}

/// Compone `text` con el motor tipográfico (una línea, sin
/// wrapping a densidad lógica 1) y extrae su geometría.
/// Es exactamente la configuración que usa `Layout::measure`.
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

/// Extrae la geometría de la primera línea de un resultado de
/// `TextLayout` (las demás líneas no aplican a campos de una línea).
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

/// Geometría de texto multilínea: líneas ya compuestas
/// (una `TextGeometry` por línea lógica, sin wrapping) con
/// sus offsets iniciales en bytes dentro del buffer
/// completo. Permite cursor por offset, hit-testing por
/// punto y rectángulos de selección por línea (06E).
#[derive(Debug, Clone, PartialEq)]
pub struct MultilineTextGeometry {
    lines: Vec<TextGeometry>,
    line_starts: Vec<usize>,
    line_height: f32,
    width: f32,
}

impl MultilineTextGeometry {
    /// Construye desde geometrías por línea y sus offsets
    /// iniciales. `line_starts.len()` debe igualar el número
    /// de líneas; una lista vacía equivale a una línea vacía.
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

    /// Geometría desde un `LayoutResult` multilínea de un
    /// único bloque de texto (los offsets por línea se
    /// derivan de los glifos: inicio = byte del primer glifo
    /// de la línea, o el fin de la anterior si está vacía).
    pub fn from_layout_result(
        layout: &crate::typography::LayoutResult,
        text: &str,
    ) -> Self {
        if layout.lines.is_empty() {
            return Self::new(vec![TextGeometry::empty()], vec![0], 1.0, 0.0);
        }
        let mut lines = Vec::with_capacity(layout.lines.len());
        let mut starts = Vec::with_capacity(layout.lines.len());
        let mut cursor = 0usize;
        for line in &layout.lines {
            let start = line
                .glyphs
                .first()
                .map(|g| g.byte_index)
                .unwrap_or(cursor);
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
            // Saltar el salto de línea entre líneas lógicas.
            if text.get(cursor..).is_some_and(|rest| rest.starts_with("\r\n")) {
                cursor += 2;
            } else if text.get(cursor..).is_some_and(|rest| rest.starts_with('\n')) {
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

    /// Línea que contiene `byte_offset` (la última si el
    /// offset está en el salto final o más allá).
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

    /// Posición lógica `(x, y)` del cursor para un offset:
    /// `y` es el borde superior de su línea.
    pub fn cursor_position(&self, byte_offset: usize) -> (f32, f32) {
        let line = self.line_of(byte_offset);
        let local = byte_offset.saturating_sub(self.line_starts[line]);
        let x = self.lines[line].cursor_x(local);
        (x, line as f32 * self.line_height)
    }

    /// Offset de inserción más cercano al punto `(x, y)`
    /// lógicos (misma regla de desempate que `hit_test`).
    pub fn offset_at(&self, x: f32, y: f32) -> usize {
        let line = ((y / self.line_height).floor() as i64)
            .clamp(0, self.lines.len() as i64 - 1) as usize;
        self.line_starts[line] + self.lines[line].hit_test(x)
    }

    /// Rectángulos `(x, y, ancho, alto)` de la selección
    /// `[start, end)` por línea, sin segmentos de ancho cero
    /// salvo el cursor colapsado (un rect de ancho 0).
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
