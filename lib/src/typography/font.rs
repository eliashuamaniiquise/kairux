use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use super::{FontFamily, FontStyle, FontWeight, FontWidth};

/// Font byte storage (KPA-09A): owned bytes, or a filesystem
/// path loaded on first use (system-font discovery registers
/// paths only, so startup pays a directory walk, not file
/// reads or parses).
#[derive(Debug, Clone)]
enum Data {
    Owned(Arc<[u8]>),
    Lazy {
        path: PathBuf,
        len: usize,
        loaded: OnceLock<Arc<[u8]>>,
    },
}

impl Data {
    fn get(&self) -> &Arc<[u8]> {
        match self {
            Data::Owned(bytes) => bytes,
            Data::Lazy { path, loaded, .. } => loaded.get_or_init(|| {
                std::fs::read(path)
                    .map(Arc::from)
                    .unwrap_or_else(|_| Arc::from(&[][..]))
            }),
        }
    }
}

/// Representación de una fuente tipográfica.
#[derive(Debug, Clone)]
pub struct Font {
    family: FontFamily,
    weight: FontWeight,
    style: FontStyle,
    width: FontWidth,
    data: Data,
}

impl Font {
    /// Crea una fuente a partir de sus datos binarios.
    pub fn new(family: FontFamily, data: impl Into<Arc<[u8]>>) -> Self {
        Self {
            family,
            weight: FontWeight::Regular,
            style: FontStyle::Normal,
            width: FontWidth::Normal,
            data: Data::Owned(data.into()),
        }
    }

    /// Lazy font backed by a filesystem path (KPA-09A
    /// discovery): bytes are read on first `data()` access.
    pub(crate) fn from_path(family: FontFamily, path: PathBuf, len: usize) -> Self {
        Self {
            family,
            weight: FontWeight::Regular,
            style: FontStyle::Normal,
            width: FontWidth::Normal,
            data: Data::Lazy {
                path,
                len,
                loaded: OnceLock::new(),
            },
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

    /// Datos originales de la fuente. For path-backed fonts
    /// this loads the file on first call.
    pub fn data(&self) -> &[u8] {
        self.data.get().as_ref()
    }

    /// Shared font bytes (for parsed-font caching). Loads
    /// path-backed fonts on first call.
    pub fn data_arc(&self) -> std::sync::Arc<[u8]> {
        self.data.get().clone()
    }

    /// Reads a byte range without necessarily loading the
    /// whole font (KPA-04B coverage extraction): owned fonts
    /// copy the slice; path-backed fonts `pread` the range
    /// (no full-file load). `None` on out-of-bounds or I/O
    /// failure.
    pub(crate) fn read_range(&self, offset: usize, len: usize) -> Option<Vec<u8>> {
        match &self.data {
            Data::Owned(bytes) => bytes.get(offset..offset.checked_add(len)?).map(<[u8]>::to_vec),
            Data::Lazy { path, loaded, .. } => {
                if let Some(bytes) = loaded.get() {
                    return bytes.get(offset..offset.checked_add(len)?).map(<[u8]>::to_vec);
                }
                use std::io::{Read, Seek, SeekFrom};
                let mut file = std::fs::File::open(path).ok()?;
                file.seek(SeekFrom::Start(offset as u64)).ok()?;
                let mut buf = vec![0u8; len];
                file.read_exact(&mut buf).ok()?;
                Some(buf)
            }
        }
    }

    /// Tamaño de la fuente en bytes.
    pub fn size_bytes(&self) -> usize {
        match &self.data {
            Data::Owned(bytes) => bytes.len(),
            Data::Lazy { len, .. } => *len,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.size_bytes() == 0
    }
}
