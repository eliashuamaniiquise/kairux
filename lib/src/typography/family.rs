use std::sync::Arc;

/// Identifica una familia tipográfica.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum FontFamily {
    #[default]
    Roboto,

    /// Familia personalizada registrada por el desarrollador.
    Custom(Arc<str>),
}

impl FontFamily {
    /// Crea una referencia a una familia personalizada.
    pub fn custom(name: impl Into<Arc<str>>) -> Self {
        Self::Custom(name.into())
    }

    /// Obtiene el nombre de la familia tipográfica.
    pub fn name(&self) -> &str {
        match self {
            Self::Roboto => "Roboto",
            Self::Custom(name) => name.as_ref(),
        }
    }
}

impl std::fmt::Display for FontFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}
