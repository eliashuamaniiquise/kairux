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
                // H-03: validate against the *opened* file
                // before allocating — the declared table
                // length comes from untrusted font bytes and
                // must never size an allocation by itself.
                // The metadata of the opened handle is the
                // authority (handles truncation/modification
                // since discovery). A single range is also
                // capped: legitimate consumers (directory,
                // cmap table) are far below it, and larger
                // requests degrade to `None` (callers fall
                // back to full parse) instead of forcing a
                // huge allocation.
                const MAX_LAZY_RANGE: usize = 64 * 1024 * 1024;
                if len > MAX_LAZY_RANGE {
                    return None;
                }
                let end = offset.checked_add(len)?;
                use std::io::{Read, Seek, SeekFrom};
                let mut file = std::fs::File::open(path).ok()?;
                let file_len = file.metadata().ok()?.len();
                if u64::try_from(end).ok()? > file_len {
                    return None;
                }
                file.seek(SeekFrom::Start(offset as u64)).ok()?;
                let mut buf = Vec::new();
                // Fallible reserve: allocation failure is a
                // clean `None`, never an abort.
                buf.try_reserve_exact(len).ok()?;
                buf.resize(len, 0);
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


#[cfg(test)]
mod read_range_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn temp_font(bytes: &[u8]) -> (Font, PathBuf) {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "kairux-read-range-test-{}-{}.ttf",
            std::process::id(),
            n
        ));
        std::fs::write(&path, bytes).expect("write temp font");
        (
            Font::from_path(FontFamily::Roboto, path.clone(), bytes.len()),
            path,
        )
    }

    const DATA: [u8; 64] = [7u8; 64];

    #[test]
    fn lazy_range_within_file_reads_bytes() {
        let (font, path) = temp_font(&DATA);
        assert_eq!(font.read_range(2, 4).as_deref(), Some(&DATA[2..6][..]));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn lazy_range_beyond_eof_is_none_without_huge_allocation() {
        let (font, path) = temp_font(&DATA);
        // Declared lengths far beyond the 64-byte file must
        // be rejected before any allocation sized by them.
        assert_eq!(font.read_range(32, 1024), None);
        assert_eq!(font.read_range(0, 1 << 31), None);
        assert_eq!(font.read_range(0, usize::MAX), None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn lazy_range_offset_overflow_is_none() {
        let (font, path) = temp_font(&DATA);
        assert_eq!(font.read_range(usize::MAX - 1, 16), None);
        assert_eq!(font.read_range(usize::MAX, 0), None);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn lazy_range_after_truncation_uses_opened_file_metadata() {
        let (font, path) = temp_font(&[9u8; 100]);
        // File shrinks after registration: the opened
        // handle's metadata is authoritative.
        std::fs::write(&path, [9u8; 10]).expect("truncate temp font");
        assert_eq!(font.read_range(0, 50), None);
        assert_eq!(font.read_range(0, 10).map(|v| v.len()), Some(10));
        let _ = std::fs::remove_file(path);
    }
}
