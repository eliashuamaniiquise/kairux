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
