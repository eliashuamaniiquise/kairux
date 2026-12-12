use std::collections::HashMap;
use std::fmt;

use super::{
    CacheStats,
    Font,
    FontFamily,
    FontId,
    FontMetrics,
    FontParseError,
    FontParser,
    FontStyle,
    FontWeight,
    FontWidth,
    Glyph,
    GlyphCache,
    GlyphId,
    GlyphKey,
    RasterError,
    Rasterizer,
    TextStyle,
    RasterConfig,
    RasterQuality,
    SubpixelOffset,
    HintingConfig,
    HintingMode,
    GammaMode,
    LayoutConfig,
    LayoutError,
    LayoutResult,
    TextLayout,
};

/// Errores del administrador tipográfico.
#[derive(Debug)]
pub enum FontManagerError {
    Parse(FontParseError),
    Raster(RasterError),
    Layout(LayoutError),
    InvalidConfig,
    FontNotFound,
    FamilyNotFound,
    GlyphNotFound(char),
    InvalidSize,
    IdExhausted,
    /// An operation the active backend cannot execute
    /// (e.g. strict GPU preference with an unsupported
    /// scene). Carries a human-readable reason.
    Unsupported(String),
}

impl fmt::Display for FontManagerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(error) => write!(f, "{error}"),
            Self::Raster(error) => write!(f, "{error}"),
            Self::Layout(error) => write!(f, "{error}"),
            Self::InvalidConfig => write!(f, "Invalid raster configuration"),
            Self::FontNotFound => write!(f, "Font not found"),
            Self::FamilyNotFound => write!(f, "Font family not found"),
            Self::GlyphNotFound(character) => {
                write!(f, "Glyph not found: {character}")
            }
            Self::InvalidSize => write!(f, "Invalid font size"),
            Self::IdExhausted => write!(f, "Font identifiers exhausted"),
        Self::Unsupported(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for FontManagerError {}

impl From<FontParseError> for FontManagerError {
    fn from(error: FontParseError) -> Self {
        Self::Parse(error)
    }
}

impl From<RasterError> for FontManagerError {
    fn from(error: RasterError) -> Self {
        Self::Raster(error)
    }
}

impl From<LayoutError> for FontManagerError {
    fn from(error: LayoutError) -> Self {
        Self::Layout(error)
    }
}

/// Resultado de composición asociado a una fuente registrada.
#[derive(Debug, Clone, PartialEq)]
pub struct ManagedLayout {
    pub font_id: FontId,
    pub layout: LayoutResult,
}

/// Administrador central de fuentes de Kairux.
pub struct FontManager {
    fonts: HashMap<FontId, Font>,

    cache: GlyphCache,

    default_family: FontFamily,

    next_id: u64,

    raster_config: RasterConfig,
    hinting_config: HintingConfig,
    gamma_mode: GammaMode,
}

impl FontManager {
    /// Crea un administrador sin fuentes registradas.
    pub fn new() -> Self {
        Self {
            fonts: HashMap::new(),
            cache: GlyphCache::default(),
            default_family: FontFamily::Roboto,
            next_id: 1,
            raster_config: RasterConfig::default(),
            hinting_config: HintingConfig::new(HintingMode::None),
            gamma_mode: GammaMode::default(),
        }
    }

    /// Crea un administrador con las fuentes integradas.
    pub fn with_builtin_fonts() -> Result<Self, FontManagerError> {
        let mut manager = Self::new();

        manager.load_builtin_fonts()?;

        Ok(manager)
    }

    /// Registra una fuente después de validar su formato.
    pub fn register(
        &mut self,
        font: Font,
    ) -> Result<FontId, FontManagerError> {
        FontParser::parse(&font)?;

        let id = FontId(self.next_id);

        self.next_id = self.next_id
            .checked_add(1)
            .ok_or(FontManagerError::IdExhausted)?;

        self.fonts.insert(id, font);

        Ok(id)
    }

    /// Elimina una fuente y sus glifos almacenados.
    pub fn unregister(&mut self, id: FontId) -> bool {
        if self.fonts.remove(&id).is_some() {
            self.cache.remove_font(id);

            true
        } else {
            false
        }
    }

    /// Obtiene una fuente registrada.
    pub fn font(&self, id: FontId) -> Option<&Font> {
        self.fonts.get(&id)
    }

    /// Cantidad de fuentes registradas.
    pub fn len(&self) -> usize {
        self.fonts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    /// Obtiene la familia predeterminada.
    pub fn default_family(&self) -> &FontFamily {
        &self.default_family
    }

    /// Cambia la familia predeterminada.
    pub fn set_default_family(
        &mut self,
        family: FontFamily,
    ) -> Result<(), FontManagerError> {
        if !self.has_family(&family) {
            return Err(FontManagerError::FamilyNotFound);
        }

        self.default_family = family;

        Ok(())
    }

    /// Comprueba si existe una familia registrada.
    pub fn has_family(&self, family: &FontFamily) -> bool {
        self.fonts.values()
            .any(|font| font.family() == family)
    }

    /// Selecciona la variante más cercana al estilo solicitado.
    pub fn resolve(
        &self,
        family: &FontFamily,
        style: &TextStyle,
    ) -> Option<FontId> {
        self.fonts
            .iter()
            .filter(|(_, font)| {
                font.family() == family
            })
            .min_by_key(|(id, font)| {
                (
                    Self::style_distance(
                        font.style(),
                        style.style,
                    ),
                    Self::width_distance(
                        font.width(),
                        style.width,
                    ),
                    font.weight().value()
                        .abs_diff(style.weight.value()),
                    id.0,
                )
            })
            .map(|(id, _)| *id)
    }

    fn style_distance(
        current: FontStyle,
        requested: FontStyle,
    ) -> u8 {
        match (current, requested) {
            (a, b) if a == b => 0,

            (FontStyle::Italic, FontStyle::Oblique)
            | (FontStyle::Oblique, FontStyle::Italic) => 1,

            _ => 2,
        }
    }

    fn width_distance(
        current: FontWidth,
        requested: FontWidth,
    ) -> u8 {
        fn value(width: FontWidth) -> u8 {
            match width {
                FontWidth::Condensed => 0,
                FontWidth::SemiCondensed => 1,
                FontWidth::Normal => 2,
            }
        }

        value(current).abs_diff(value(requested))
    }

    /// Selecciona una fuente con respaldo en la familia
    /// predeterminada.
    pub fn resolve_with_fallback(
        &self,
        family: &FontFamily,
        style: &TextStyle,
    ) -> Option<FontId> {
        self.resolve(family, style)
            .or_else(|| {
                self.resolve(&self.default_family, style)
            })
    }

    /// Obtiene las métricas generales de una fuente.
    pub fn metrics(
        &self,
        id: FontId,
    ) -> Result<FontMetrics, FontManagerError> {
        let font = self.font(id)
            .ok_or(FontManagerError::FontNotFound)?;

        let parser = FontParser::parse(font)?;

        Ok(*parser.metrics())
    }

    /// Obtiene el identificador de un carácter Unicode.
    pub fn glyph_id(
        &self,
        font_id: FontId,
        character: char,
    ) -> Result<Option<GlyphId>, FontManagerError> {
        let font = self.font(font_id)
            .ok_or(FontManagerError::FontNotFound)?;

        let parser = FontParser::parse(font)?;

        Ok(parser.glyph_id(character)?)
    }

    /// Obtiene un glifo desde el caché o lo rasteriza.
    ///
    /// size corresponde al tamaño físico en píxeles.
    pub fn glyph(
        &mut self,
        font_id: FontId,
        glyph_id: GlyphId,
        size: f32,
    ) -> Result<Glyph, FontManagerError> {
        self.glyph_at(font_id, glyph_id, size, SubpixelOffset::ZERO)
    }

    /// Obtiene un glifo con la configuración actual y fase de pantalla.
    pub fn glyph_at(
        &mut self,
        font_id: FontId,
        glyph_id: GlyphId,
        size: f32,
        offset: SubpixelOffset,
    ) -> Result<Glyph, FontManagerError> {
        let config = self.raster_config;
        let hinting = self.hinting_config;
        self.glyph_with_config(font_id, glyph_id, size, &config, offset, &hinting)
    }

    /// Rasteriza y almacena una variante independiente del glifo.
    pub fn glyph_with_config(
        &mut self,
        font_id: FontId,
        glyph_id: GlyphId,
        size: f32,
        config: &RasterConfig,
        offset: SubpixelOffset,
        hinting: &HintingConfig,
    ) -> Result<Glyph, FontManagerError> {
        if !size.is_finite() || size <= 0.0 || size > 512.0 {
            return Err(FontManagerError::InvalidSize);
        }
        if !hinting.is_valid() {
            return Err(FontManagerError::InvalidConfig);
        }
        if !self.fonts.contains_key(&font_id) {
            return Err(FontManagerError::FontNotFound);
        }
        let key = GlyphKey::with_config(font_id, glyph_id, size, config, offset, hinting)
            .ok_or(FontManagerError::InvalidConfig)?;

        if let Some(glyph) = self.cache.get(&key) {
            return Ok(glyph);
        }

        let font = self.font(font_id)
            .ok_or(FontManagerError::FontNotFound)?;
        let parser = FontParser::parse(font)?;
        let glyph = Rasterizer::rasterize_with_config(
            &parser, glyph_id, size, config, offset, hinting,
        )?;
        self.cache.insert(key, glyph.clone());
        Ok(glyph)
    }

    /// Obtiene un glifo a partir de un carácter Unicode.
    pub fn glyph_for_char(
        &mut self,
        font_id: FontId,
        character: char,
        size: f32,
    ) -> Result<Glyph, FontManagerError> {
        let id = self.glyph_id(font_id, character)?
            .ok_or(
                FontManagerError::GlyphNotFound(character)
            )?;

        self.glyph(font_id, id, size)
    }

    /// Obtiene un carácter con fase subpíxel.
    pub fn glyph_for_char_at(
        &mut self,
        font_id: FontId,
        character: char,
        size: f32,
        offset: SubpixelOffset,
    ) -> Result<Glyph, FontManagerError> {
        let id = self.glyph_id(font_id, character)?
            .ok_or(FontManagerError::GlyphNotFound(character))?;
        self.glyph_at(font_id, id, size, offset)
    }

    /// Configuración predeterminada para nuevas solicitudes de glifos.
    pub fn raster_config(&self) -> RasterConfig {
        self.raster_config
    }

    pub fn set_raster_config(&mut self, config: RasterConfig) {
        self.raster_config = config;
    }

    pub fn set_quality(&mut self, quality: RasterQuality) {
        self.raster_config.set_quality(quality);
    }

    pub fn hinting_config(&self) -> HintingConfig {
        self.hinting_config
    }

    pub fn set_hinting_config(&mut self, config: HintingConfig) -> Result<(), FontManagerError> {
        if !config.is_valid() {
            return Err(FontManagerError::InvalidConfig);
        }
        self.hinting_config = config;
        Ok(())
    }

    /// Gamma pertenece al compositor, no a la clave del glifo.
    pub fn gamma_mode(&self) -> GammaMode {
        self.gamma_mode
    }

    pub fn set_gamma_mode(&mut self, mode: GammaMode) {
        self.gamma_mode = mode;
    }

    /// Compone texto sin rasterizar ni modificar el caché.
    pub fn layout(
        &self,
        family: &FontFamily,
        text: &str,
        style: &TextStyle,
        config: &LayoutConfig,
    ) -> Result<ManagedLayout, FontManagerError> {
        let font_id = self.resolve_with_fallback(family, style)
            .ok_or(FontManagerError::FamilyNotFound)?;
        self.layout_with_font(font_id, text, style, config)
    }

    pub fn layout_with_font(
        &self,
        font_id: FontId,
        text: &str,
        style: &TextStyle,
        config: &LayoutConfig,
    ) -> Result<ManagedLayout, FontManagerError> {
        let font = self.font(font_id).ok_or(FontManagerError::FontNotFound)?;
        let parser = FontParser::parse(font)?;
        let layout = TextLayout::layout(&parser, text, style, config)?;
        Ok(ManagedLayout { font_id, layout })
    }

    /// Estadísticas del caché.
    pub fn cache_stats(&self) -> CacheStats {
        self.cache.stats()
    }

    /// Modifica el presupuesto del caché.
    pub fn set_cache_limit(&mut self, bytes: usize) {
        self.cache.set_max_bytes(bytes);
    }

    /// Libera los glifos rasterizados.
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Reinicia las estadísticas del caché.
    pub fn reset_cache_stats(&mut self) {
        self.cache.reset_stats();
    }

    /// Registra las variantes iniciales de Roboto.
    fn load_builtin_fonts(
        &mut self,
    ) -> Result<(), FontManagerError> {
        let regular = Font::new(
            FontFamily::Roboto,
            include_bytes!(
                "../../assets/fonts/Roboto/static/Roboto-Regular.ttf"
            ).as_slice(),
        );

        let medium = Font::new(
            FontFamily::Roboto,
            include_bytes!(
                "../../assets/fonts/Roboto/static/Roboto-Medium.ttf"
            ).as_slice(),
        )
        .with_weight(FontWeight::Medium);

        let bold = Font::new(
            FontFamily::Roboto,
            include_bytes!(
                "../../assets/fonts/Roboto/static/Roboto-Bold.ttf"
            ).as_slice(),
        )
        .with_weight(FontWeight::Bold);

        let italic = Font::new(
            FontFamily::Roboto,
            include_bytes!(
                "../../assets/fonts/Roboto/static/Roboto-Italic.ttf"
            ).as_slice(),
        )
        .with_style(FontStyle::Italic);

        let bold_italic = Font::new(
            FontFamily::Roboto,
            include_bytes!(
                "../../assets/fonts/Roboto/static/Roboto-BoldItalic.ttf"
            ).as_slice(),
        )
        .with_weight(FontWeight::Bold)
        .with_style(FontStyle::Italic);

        self.register(regular)?;
        self.register(medium)?;
        self.register(bold)?;
        self.register(italic)?;
        self.register(bold_italic)?;

        Ok(())
    }
}

impl Default for FontManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_builtin_fonts() {
        let manager = FontManager::with_builtin_fonts()
            .unwrap();

        assert_eq!(manager.len(), 5);

        assert!(manager.has_family(
            &FontFamily::Roboto
        ));
    }

    #[test]
    fn resolve_bold_font() {
        let manager = FontManager::with_builtin_fonts()
            .unwrap();

        let style = TextStyle::new(24.0)
            .weight(FontWeight::Bold);

        let id = manager.resolve(
            &FontFamily::Roboto,
            &style,
        ).unwrap();

        let font = manager.font(id).unwrap();

        assert_eq!(font.weight(), FontWeight::Bold);
    }

    #[test]
    fn rasterize_and_cache_glyph() {
        let mut manager = FontManager::with_builtin_fonts()
            .unwrap();

        let style = TextStyle::new(24.0);

        let id = manager.resolve(
            &FontFamily::Roboto,
            &style,
        ).unwrap();

        let first = manager.glyph_for_char(
            id,
            'A',
            24.0,
        ).unwrap();

        let second = manager.glyph_for_char(
            id,
            'A',
            24.0,
        ).unwrap();

        assert_eq!(
            first.coverage(),
            second.coverage(),
        );

        assert_eq!(manager.cache_stats().hits, 1);
        assert_eq!(manager.cache_stats().misses, 1);
    }

    #[test]
    fn unregister_font() {
        let mut manager = FontManager::with_builtin_fonts()
            .unwrap();

        let id = manager.resolve(
            &FontFamily::Roboto,
            &TextStyle::default(),
        ).unwrap();

        manager.glyph_for_char(
            id,
            'A',
            24.0,
        ).unwrap();

        assert!(manager.unregister(id));

        assert!(manager.font(id).is_none());
        assert_eq!(manager.cache_stats().entries, 0);
    }

    #[test]
    fn resolve_fallback_family() {
        let manager = FontManager::with_builtin_fonts()
            .unwrap();

        let family = FontFamily::custom("Unknown");

        let id = manager.resolve_with_fallback(
            &family,
            &TextStyle::default(),
        ).unwrap();

        let font = manager.font(id).unwrap();

        assert_eq!(
            font.family(),
            &FontFamily::Roboto,
        );
    }

    fn regular_id(manager: &FontManager) -> FontId {
        manager.resolve(&FontFamily::Roboto, &TextStyle::default()).unwrap()
    }

    #[test]
    fn default_raster_configuration() {
        let manager = FontManager::new();
        assert_eq!(manager.raster_config().quality(), RasterQuality::High);
        assert_eq!(manager.hinting_config().mode, HintingMode::None);
    }

    #[test]
    fn quality_variants_are_cached() {
        let mut manager = FontManager::with_builtin_fonts().unwrap();
        let id = regular_id(&manager);
        manager.glyph_for_char(id, 'A', 16.0).unwrap();
        manager.set_quality(RasterQuality::Ultra);
        manager.glyph_for_char(id, 'A', 16.0).unwrap();
        manager.set_quality(RasterQuality::High);
        manager.glyph_for_char(id, 'A', 16.0).unwrap();
        assert_eq!(manager.cache_stats().entries, 2);
        assert_eq!(manager.cache_stats().hits, 1);
        assert_eq!(manager.cache_stats().misses, 2);
    }

    #[test]
    fn subpixel_variants_are_cached() {
        let mut manager = FontManager::with_builtin_fonts().unwrap();
        let id = regular_id(&manager);
        let offset = SubpixelOffset::new(1, 2).unwrap();
        manager.glyph_for_char(id, 'A', 16.0).unwrap();
        let first = manager.glyph_for_char_at(id, 'A', 16.0, offset).unwrap();
        let second = manager.glyph_for_char_at(id, 'A', 16.0, offset).unwrap();
        assert_eq!(first.coverage(), second.coverage());
        assert_eq!(manager.cache_stats().entries, 2);
        assert_eq!(manager.cache_stats().hits, 1);
    }

    #[test]
    fn hinting_variants_are_cached() {
        let mut manager = FontManager::with_builtin_fonts().unwrap();
        let id = regular_id(&manager);
        let first = manager.glyph_for_char(id, 'A', 12.0).unwrap();
        manager.set_hinting_config(HintingConfig::new(HintingMode::Light)).unwrap();
        let second = manager.glyph_for_char(id, 'A', 12.0).unwrap();
        assert_eq!(first.advance_x(), second.advance_x());
        assert_eq!(manager.cache_stats().entries, 2);
    }

    #[test]
    fn gamma_does_not_duplicate_cache() {
        let mut manager = FontManager::with_builtin_fonts().unwrap();
        let id = regular_id(&manager);
        manager.glyph_for_char(id, 'A', 16.0).unwrap();
        manager.set_gamma_mode(GammaMode::Srgb);
        manager.glyph_for_char(id, 'A', 16.0).unwrap();
        assert_eq!(manager.cache_stats().entries, 1);
        assert_eq!(manager.cache_stats().hits, 1);
    }

    #[test]
    fn reject_invalid_hinting_configuration() {
        let mut manager = FontManager::new();
        let before = manager.hinting_config();
        assert!(manager.set_hinting_config(before.with_strength(f32::NAN)).is_err());
        assert_eq!(manager.hinting_config(), before);
    }

    #[test]
    fn layout_and_rasterize_positioned_glyphs() {
        let mut manager = FontManager::with_builtin_fonts().unwrap();
        let managed = manager.layout(
            &FontFamily::Roboto, "AV año", &TextStyle::new(16.0),
            &LayoutConfig::new().density(2.0),
        ).unwrap();
        assert_eq!(managed.layout.glyph_count(), 6);
        assert_eq!(managed.layout.font_size, 32.0);
        assert_eq!(manager.cache_stats().entries, 0);
        for line in &managed.layout.lines {
            for positioned in &line.glyphs {
                let glyph = manager.glyph_at(
                    managed.font_id, positioned.id, managed.layout.font_size,
                    positioned.position.offset,
                ).unwrap();
                assert_eq!(glyph.id(), positioned.id);
                assert_eq!(glyph.coverage().len(), glyph.width() * glyph.height());
                assert!((glyph.advance_x() - positioned.advance_x).abs() < 0.001);
            }
        }
        assert!(manager.cache_stats().entries > 0);
    }

    #[test]
    fn layout_uses_family_fallback() {
        let manager = FontManager::with_builtin_fonts().unwrap();
        let managed = manager.layout(
            &FontFamily::custom("Unknown"), "Kairux", &TextStyle::default(),
            &LayoutConfig::default(),
        ).unwrap();
        assert_eq!(managed.font_id, regular_id(&manager));
    }

    #[test]
    fn explicit_configuration_preserves_defaults() {
        let mut manager = FontManager::with_builtin_fonts().unwrap();
        let id = regular_id(&manager);
        let glyph_id = manager.glyph_id(id, 'A').unwrap().unwrap();
        manager.glyph_with_config(id, glyph_id, 16.0,
            &RasterConfig::new(RasterQuality::Low), SubpixelOffset::ZERO,
            &HintingConfig::new(HintingMode::None)).unwrap();
        assert_eq!(manager.raster_config().quality(), RasterQuality::High);
    }
}
