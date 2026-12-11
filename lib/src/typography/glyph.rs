use std::sync::Arc;

/// Identificador de un glifo dentro de una fuente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphId(pub u16);

/// Métricas de posicionamiento y dimensiones de un glifo.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GlyphMetrics {
    pub width: usize,
    pub height: usize,

    pub bearing_x: i32,
    pub bearing_y: i32,

    pub advance_x: f32,
    pub advance_y: f32,
}

/// Representación de un glifo rasterizado.
#[derive(Debug, Clone)]
pub struct Glyph {
    id: GlyphId,
    metrics: GlyphMetrics,
    coverage: Arc<[u8]>,
}

impl Glyph {
    pub fn new(
        id: GlyphId,
        metrics: GlyphMetrics,
        coverage: impl Into<Arc<[u8]>>,
    ) -> Option<Self> {
        let coverage = coverage.into();

        let expected = metrics.width.checked_mul(metrics.height)?;

        if coverage.len() != expected {
            return None;
        }

        Some(Self {
            id,
            metrics,
            coverage,
        })
    }

    pub fn id(&self) -> GlyphId {
        self.id
    }

    pub fn metrics(&self) -> &GlyphMetrics {
        &self.metrics
    }

    pub fn coverage(&self) -> &[u8] {
        self.coverage.as_ref()
    }

    pub fn width(&self) -> usize {
        self.metrics.width
    }

    pub fn height(&self) -> usize {
        self.metrics.height
    }

    pub fn advance_x(&self) -> f32 {
        self.metrics.advance_x
    }

    pub fn is_empty(&self) -> bool {
        self.coverage.is_empty()
    }

    /// Obtiene la cobertura de un píxel del glifo.
    pub fn pixel(&self, x: usize, y: usize) -> Option<u8> {
        if x >= self.width() || y >= self.height() {
            return None;
        }

        self.coverage
            .get(y * self.width() + x)
            .copied()
    }
}