use std::sync::Arc;

use super::{FontFamily, FontStyle, FontWeight, FontWidth};

/// Representación de una fuente tipográfica.
#[derive(Debug, Clone)]
pub struct Font {
    family: FontFamily,
    weight: FontWeight,
    style: FontStyle,
    width: FontWidth,
    data: Arc<[u8]>,
}

impl Font {
    /// Crea una fuente a partir de sus datos binarios.
    pub fn new(family: FontFamily, data: impl Into<Arc<[u8]>>) -> Self {
        Self {
            family,
            weight: FontWeight::Regular,
            style: FontStyle::Normal,
            width: FontWidth::Normal,
            data: data.into(),
        }
    }

    // Configuración

    pub fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    pub fn with_style(mut self, style: FontStyle) -> Self {
        self.style = style;
        self
    }

    pub fn with_width(mut self, width: FontWidth) -> Self {
        self.width = width;
        self
    }

    // Propiedades

    pub fn family(&self) -> &FontFamily {
        &self.family
    }

    pub fn weight(&self) -> FontWeight {
        self.weight
    }

    pub fn style(&self) -> FontStyle {
        self.style
    }

    pub fn width(&self) -> FontWidth {
        self.width
    }

    /// Datos originales de la fuente.
    pub fn data(&self) -> &[u8] {
        self.data.as_ref()
    }

    /// Shared font bytes (for parsed-font caching).
    pub fn data_arc(&self) -> std::sync::Arc<[u8]> {
        self.data.clone()
    }

    /// Tamaño de la fuente en bytes.
    pub fn size_bytes(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}
