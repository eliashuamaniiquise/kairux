use std::sync::Arc;

/// Identifies a typographic family.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum FontFamily {
    #[default]
    Roboto,

    /// Custom family registered by the developer.
    Custom(Arc<str>),
}

impl FontFamily {
    /// Creates a reference to a custom family.
    pub fn custom(name: impl Into<Arc<str>>) -> Self {
        Self::Custom(name.into())
    }

    /// Returns the name of the typographic family.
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
