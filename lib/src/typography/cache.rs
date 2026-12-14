use std::collections::HashMap;

use super::{
    Glyph,
    GlyphId,
    RasterQuality,
    RasterConfig,
    SubpixelOffset,
    HintingMode,
    HintingConfig,
};

/// Identificador único de una fuente registrada.
///
/// Debe ser asignado por FontManager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontId(pub u64);

/// Identifica una configuración de hinting.
///
/// Los valores f32 se almacenan como bits para
/// permitir comparaciones exactas y operaciones Hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HintingKey {
    mode: HintingMode,
    max_size: u32,
    strength: u32,
    alignment_threshold: u32,
}

impl HintingKey {
    pub const NONE: Self = Self {
        mode: HintingMode::None,
        max_size: 0,
        strength: 0,
        alignment_threshold: 0,
    };

    pub fn new(
        config: &HintingConfig,
        size: f32,
    ) -> Option<Self> {
        if !config.is_valid()
            || !size.is_finite()
            || size <= 0.0
            || size > 4096.0
        {
            return None;
        }

        // Normalizar configuraciones sin efecto.
        if !config.is_enabled(size)
            || size >= config.max_size
        {
            return Some(Self::NONE);
        }

        Some(Self {
            mode: config.mode,
            max_size: Self::float_bits(config.max_size),
            strength: Self::float_bits(config.strength),
            alignment_threshold: Self::float_bits(
                config.alignment_threshold,
            ),
        })
    }

    /// Normaliza -0.0 y 0.0.
    fn float_bits(value: f32) -> u32 {
        if value == 0.0 {
            0
        } else {
            value.to_bits()
        }
    }

    pub const fn mode(&self) -> HintingMode {
        self.mode
    }

    pub fn is_disabled(&self) -> bool {
        self.mode == HintingMode::None
    }

    /// Reconstruye la configuración original.
    pub fn config(&self) -> HintingConfig {
        if self.is_disabled() {
            return HintingConfig::new(
                HintingMode::None,
            );
        }

        HintingConfig {
            mode: self.mode,

            max_size: f32::from_bits(
                self.max_size,
            ),

            strength: f32::from_bits(
                self.strength,
            ),

            alignment_threshold: f32::from_bits(
                self.alignment_threshold,
            ),
        }
    }
}

impl Default for HintingKey {
    fn default() -> Self {
        Self::NONE
    }
}

/// Identifica un glifo rasterizado dentro del caché.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub font_id: FontId,
    pub glyph_id: GlyphId,

    size: u32,

    quality: RasterQuality,
    subpixel: SubpixelOffset,
    hinting: HintingKey,
}

impl GlyphKey {
    /// Crea una clave compatible con la API anterior.
    ///
    /// Utiliza calidad High, fase cero y hinting
    /// desactivado.
    pub fn new(
        font_id: FontId,
        glyph_id: GlyphId,
        size: f32,
    ) -> Option<Self> {
        Self::with_config(
            font_id,
            glyph_id,
            size,
            &RasterConfig::default(),
            SubpixelOffset::ZERO,
            &HintingConfig::new(HintingMode::None),
        )
    }

    /// Crea una clave con configuración completa.
    pub fn with_config(
        font_id: FontId,
        glyph_id: GlyphId,
        size: f32,
        config: &RasterConfig,
        subpixel: SubpixelOffset,
        hinting: &HintingConfig,
    ) -> Option<Self> {
        if !size.is_finite()
            || size <= 0.0
            || size > 4096.0
        {
            return None;
        }

        let hinting = HintingKey::new(
            hinting,
            size,
        )?;

        Some(Self {
            font_id,
            glyph_id,

            size: size.to_bits(),

            quality: config.quality(),
            subpixel,
            hinting,
        })
    }

    pub fn size(&self) -> f32 {
        f32::from_bits(self.size)
    }

    pub const fn quality(&self) -> RasterQuality {
        self.quality
    }

    pub const fn subpixel(&self) -> SubpixelOffset {
        self.subpixel
    }

    pub const fn hinting(&self) -> HintingKey {
        self.hinting
    }

    pub const fn raster_config(&self) -> RasterConfig {
        RasterConfig::new(self.quality)
    }

    pub fn hinting_config(&self) -> HintingConfig {
        self.hinting.config()
    }
}

/// Entrada interna del caché.
struct CacheEntry {
    glyph: Glyph,
    last_used: u64,
    bytes: usize,
}

/// Estadísticas del caché tipográfico.
#[derive(Debug, Clone, Copy, Default)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub entries: usize,
    pub used_bytes: usize,
    pub max_bytes: usize,
}

impl CacheStats {
    pub fn hit_rate(&self) -> f64 {
        let total =
            self.hits.saturating_add(self.misses);

        if total == 0 {
            return 0.0;
        }

        self.hits as f64 / total as f64
    }

    /// Proporción de consultas sin resultados.
    pub fn miss_rate(&self) -> f64 {
        let total =
            self.hits.saturating_add(self.misses);

        if total == 0 {
            return 0.0;
        }

        self.misses as f64 / total as f64
    }

    /// Proporción del presupuesto de memoria utilizado.
    pub fn memory_usage(&self) -> f64 {
        if self.max_bytes == 0 {
            return 0.0;
        }

        self.used_bytes as f64
            / self.max_bytes as f64
    }

    pub fn available_bytes(&self) -> usize {
        self.max_bytes.saturating_sub(
            self.used_bytes,
        )
    }
}

/// Caché de glifos rasterizados con política LRU.
pub struct GlyphCache {
    entries: HashMap<GlyphKey, CacheEntry>,

    max_bytes: usize,
    used_bytes: usize,

    clock: u64,

    hits: u64,
    misses: u64,
    evictions: u64,
}

impl GlyphCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),

            max_bytes,
            used_bytes: 0,

            clock: 0,

            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    fn tick(&mut self) -> u64 {
        // Evitar que el reloj saturado deje de
        // distinguir los accesos recientes.
        if self.clock == u64::MAX {
            self.rebase_clock();
        }

        self.clock += 1;

        self.clock
    }

    /// Renumera los accesos conservando su orden LRU.
    fn rebase_clock(&mut self) {
        let mut entries: Vec<_> =
            self.entries.values_mut().collect();

        entries.sort_unstable_by_key(
            |entry| entry.last_used,
        );

        let mut clock = 0_u64;

        for entry in entries {
            clock += 1;
            entry.last_used = clock;
        }

        self.clock = clock;
    }

    /// Calcula el costo aproximado de una entrada.
    fn entry_bytes(glyph: &Glyph) -> usize {
        glyph.coverage().len()
            .saturating_add(
                std::mem::size_of::<CacheEntry>(),
            )
            .saturating_add(
                std::mem::size_of::<GlyphKey>(),
            )
    }

    /// Busca un glifo y actualiza su último acceso.
    pub fn get(
        &mut self,
        key: &GlyphKey,
    ) -> Option<Glyph> {
        let now = self.tick();

        match self.entries.get_mut(key) {
            Some(entry) => {
                entry.last_used = now;

                self.hits =
                    self.hits.saturating_add(1);

                Some(entry.glyph.clone())
            }

            None => {
                self.misses =
                    self.misses.saturating_add(1);

                None
            }
        }
    }

    /// Like `get` (hit/miss statistics + LRU touch) but
    /// returns a borrowed reference instead of cloning the
    /// payload (KPA-04A backend hot path: drawing reads the
    /// coverage in place; the clone is only paid when a caller
    /// genuinely needs ownership).
    pub fn get_ref(
        &mut self,
        key: &GlyphKey,
    ) -> Option<&Glyph> {
        let now = self.tick();

        match self.entries.get_mut(key) {
            Some(entry) => {
                entry.last_used = now;

                self.hits =
                    self.hits.saturating_add(1);

                Some(&entry.glyph)
            }

            None => {
                self.misses =
                    self.misses.saturating_add(1);

                None
            }
        }
    }

    /// Counts one lookup miss (used by the peek-first
    /// borrowed path in the manager, where `get_ref` is only
    /// called on the hit branch).
    pub fn note_miss(&mut self) {
        self.misses =
            self.misses.saturating_add(1);
    }

    /// Consulta un glifo sin modificar la política
    /// LRU ni las estadísticas.
    pub fn peek(
        &self,
        key: &GlyphKey,
    ) -> Option<&Glyph> {
        self.entries
            .get(key)
            .map(|entry| &entry.glyph)
    }

    /// Inserta un glifo rasterizado en el caché.
    pub fn insert(
        &mut self,
        key: GlyphKey,
        glyph: Glyph,
    ) -> bool {
        self.insert_ref(key, glyph).is_ok()
    }

    /// `insert` returning a borrowed reference to the stored
    /// glyph on success, or the glyph itself back on failure
    /// (id mismatch / oversize / eviction exhaustion), so
    /// callers can hand the payload to the user without a
    /// clone (KPA-04A).
    pub fn insert_ref(
        &mut self,
        key: GlyphKey,
        glyph: Glyph,
    ) -> Result<&Glyph, Glyph> {
        if key.glyph_id != glyph.id() {
            return Err(glyph);
        }

        let bytes = Self::entry_bytes(&glyph);

        if bytes > self.max_bytes {
            return Err(glyph);
        }

        if let Some(previous) =
            self.entries.remove(&key)
        {
            self.used_bytes -= previous.bytes;
        }

        while bytes > self.max_bytes - self.used_bytes {
            if !self.evict_oldest() {
                return Err(glyph);
            }
        }

        let now = self.tick();

        self.entries.insert(
            key,
            CacheEntry {
                glyph,
                last_used: now,
                bytes,
            },
        );

        self.used_bytes += bytes;

        match self.entries.get(&key) {
            Some(entry) => Ok(&entry.glyph),
            None => unreachable!("just inserted"),
        }
    }

    /// Elimina el glifo utilizado menos recientemente.
    fn evict_oldest(&mut self) -> bool {
        let oldest = self.entries
            .iter()
            .min_by_key(
                |(_, entry)| entry.last_used,
            )
            .map(|(key, _)| *key);

        if let Some(key) = oldest {
            self.remove(&key);

            self.evictions =
                self.evictions.saturating_add(1);

            true
        } else {
            false
        }
    }

    pub fn remove(
        &mut self,
        key: &GlyphKey,
    ) -> bool {
        if let Some(entry) = self.entries.remove(key) {
            self.used_bytes -= entry.bytes;

            true
        } else {
            false
        }
    }

    /// Elimina todos los glifos de una fuente,
    /// incluyendo sus variantes de rasterización.
    pub fn remove_font(
        &mut self,
        font_id: FontId,
    ) {
        let mut removed_bytes = 0;

        self.entries.retain(|key, entry| {
            if key.font_id == font_id {
                removed_bytes += entry.bytes;

                false
            } else {
                true
            }
        });

        self.used_bytes -= removed_bytes;
    }

    /// Elimina todas las variantes de un glifo.
    pub fn remove_glyph(
        &mut self,
        font_id: FontId,
        glyph_id: GlyphId,
    ) {
        let mut removed_bytes = 0;

        self.entries.retain(|key, entry| {
            if key.font_id == font_id
                && key.glyph_id == glyph_id
            {
                removed_bytes += entry.bytes;

                false
            } else {
                true
            }
        });

        self.used_bytes -= removed_bytes;
    }

    /// Elimina las entradas de un nivel de calidad.
    pub fn remove_quality(
        &mut self,
        quality: RasterQuality,
    ) {
        let mut removed_bytes = 0;

        self.entries.retain(|key, entry| {
            if key.quality() == quality {
                removed_bytes += entry.bytes;

                false
            } else {
                true
            }
        });

        self.used_bytes -= removed_bytes;
    }

    /// Cuenta las variantes almacenadas de un glifo.
    pub fn variant_count(
        &self,
        font_id: FontId,
        glyph_id: GlyphId,
    ) -> usize {
        self.entries
            .keys()
            .filter(|key| {
                key.font_id == font_id
                    && key.glyph_id == glyph_id
            })
            .count()
    }

    pub fn contains(
        &self,
        key: &GlyphKey,
    ) -> bool {
        self.entries.contains_key(key)
    }

    pub fn clear(&mut self) {
        self.entries.clear();

        self.used_bytes = 0;
        self.clock = 0;
    }

    /// Libera capacidad no utilizada del HashMap.
    pub fn shrink_to_fit(&mut self) {
        self.entries.shrink_to_fit();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    pub fn available_bytes(&self) -> usize {
        self.max_bytes.saturating_sub(
            self.used_bytes,
        )
    }

    pub fn set_max_bytes(
        &mut self,
        max_bytes: usize,
    ) {
        self.max_bytes = max_bytes;

        while self.used_bytes > self.max_bytes {
            if !self.evict_oldest() {
                break;
            }
        }
    }

    pub fn stats(&self) -> CacheStats {
        CacheStats {
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
            entries: self.entries.len(),
            used_bytes: self.used_bytes,
            max_bytes: self.max_bytes,
        }
    }

    pub fn reset_stats(&mut self) {
        self.hits = 0;
        self.misses = 0;
        self.evictions = 0;
    }
}

impl Default for GlyphCache {
    fn default() -> Self {
        // Presupuesto predeterminado de 8 MiB.
        Self::new(8 * 1024 * 1024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::typography::GlyphMetrics;

    fn create_glyph(id: u16) -> Glyph {
        Glyph::new(
            GlyphId(id),
            GlyphMetrics {
                width: 10,
                height: 10,
                advance_x: 10.0,

                ..GlyphMetrics::default()
            },
            vec![255_u8; 100],
        ).unwrap()
    }

    fn create_key(id: u16) -> GlyphKey {
        GlyphKey::new(
            FontId(1),
            GlyphId(id),
            16.0,
        ).unwrap()
    }

    fn configured_key(
        id: u16,
        quality: RasterQuality,
        subpixel: SubpixelOffset,
        hinting: HintingMode,
    ) -> GlyphKey {
        GlyphKey::with_config(
            FontId(1),
            GlyphId(id),
            16.0,
            &RasterConfig::new(quality),
            subpixel,
            &HintingConfig::new(hinting),
        ).unwrap()
    }

    // -------------------------------------------------
    // PRUEBAS ORIGINALES
    // -------------------------------------------------

    #[test]
    fn insert_and_retrieve_glyph() {
        let mut cache = GlyphCache::default();

        let key = create_key(1);

        assert!(cache.insert(key, create_glyph(1)));
        assert!(cache.get(&key).is_some());

        assert_eq!(cache.stats().hits, 1);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn cache_miss() {
        let mut cache = GlyphCache::default();

        assert!(
            cache.get(&create_key(1)).is_none()
        );

        assert_eq!(cache.stats().misses, 1);
    }

    #[test]
    fn clear_cache() {
        let mut cache = GlyphCache::default();

        cache.insert(
            create_key(1),
            create_glyph(1),
        );

        cache.clear();

        assert!(cache.is_empty());
        assert_eq!(cache.used_bytes(), 0);
    }

    #[test]
    fn evict_least_recently_used() {
        let entry_bytes = 100
            + std::mem::size_of::<CacheEntry>()
            + std::mem::size_of::<GlyphKey>();

        let mut cache =
            GlyphCache::new(entry_bytes * 2);

        let first = create_key(1);
        let second = create_key(2);
        let third = create_key(3);

        assert!(
            cache.insert(first, create_glyph(1))
        );

        assert!(
            cache.insert(second, create_glyph(2))
        );

        // Actualizar el último acceso del primer glifo.
        cache.get(&first);

        assert!(
            cache.insert(third, create_glyph(3))
        );

        assert!(cache.contains(&first));
        assert!(!cache.contains(&second));
        assert!(cache.contains(&third));

        assert_eq!(cache.stats().evictions, 1);
    }

    #[test]
    fn reject_oversized_glyph() {
        let mut cache = GlyphCache::new(10);

        assert!(!cache.insert(
            create_key(1),
            create_glyph(1),
        ));

        assert!(cache.is_empty());
    }

    // -------------------------------------------------
    // CONFIGURACIÓN DE CLAVES
    // -------------------------------------------------

    #[test]
    fn default_key_is_compatible() {
        let original = create_key(1);

        let configured = configured_key(
            1,
            RasterQuality::High,
            SubpixelOffset::ZERO,
            HintingMode::None,
        );

        assert_eq!(original, configured);

        assert_eq!(
            original.quality(),
            RasterQuality::High,
        );

        assert!(original.subpixel().is_zero());
        assert!(original.hinting().is_disabled());
    }

    #[test]
    fn reject_invalid_sizes() {
        for size in [
            0.0,
            -1.0,
            4097.0,
            f32::NAN,
            f32::INFINITY,
        ] {
            assert!(
                GlyphKey::new(
                    FontId(1),
                    GlyphId(1),
                    size,
                ).is_none()
            );
        }
    }

    #[test]
    fn quality_creates_distinct_keys() {
        let low = configured_key(
            1,
            RasterQuality::Low,
            SubpixelOffset::ZERO,
            HintingMode::None,
        );

        let ultra = configured_key(
            1,
            RasterQuality::Ultra,
            SubpixelOffset::ZERO,
            HintingMode::None,
        );

        assert_ne!(low, ultra);
    }

    #[test]
    fn subpixel_creates_distinct_keys() {
        let zero = configured_key(
            1,
            RasterQuality::High,
            SubpixelOffset::ZERO,
            HintingMode::None,
        );

        let shifted = configured_key(
            1,
            RasterQuality::High,
            SubpixelOffset::new(1, 0).unwrap(),
            HintingMode::None,
        );

        assert_ne!(zero, shifted);
    }

    #[test]
    fn hinting_creates_distinct_keys() {
        let none = configured_key(
            1,
            RasterQuality::High,
            SubpixelOffset::ZERO,
            HintingMode::None,
        );

        let light = configured_key(
            1,
            RasterQuality::High,
            SubpixelOffset::ZERO,
            HintingMode::Light,
        );

        let strong = configured_key(
            1,
            RasterQuality::High,
            SubpixelOffset::ZERO,
            HintingMode::Strong,
        );

        assert_ne!(none, light);
        assert_ne!(light, strong);
        assert_ne!(none, strong);
    }

    #[test]
    fn hinting_strength_creates_distinct_keys() {
        let first = HintingConfig::new(
            HintingMode::Light,
        ).with_strength(0.25);

        let second = HintingConfig::new(
            HintingMode::Light,
        ).with_strength(0.75);

        assert_ne!(
            HintingKey::new(&first, 16.0),
            HintingKey::new(&second, 16.0),
        );
    }

    #[test]
    fn disabled_hinting_is_normalized() {
        let none = HintingConfig::new(
            HintingMode::None,
        );

        let zero_strength = HintingConfig::new(
            HintingMode::Strong,
        ).with_strength(0.0);

        assert_eq!(
            HintingKey::new(&none, 16.0),
            HintingKey::new(&zero_strength, 16.0),
        );
    }

    #[test]
    fn large_font_hinting_is_normalized() {
        let config = HintingConfig::new(
            HintingMode::Strong,
        );

        assert_eq!(
            HintingKey::new(&config, 64.0),
            Some(HintingKey::NONE),
        );
    }

    #[test]
    fn reject_invalid_hinting() {
        let config = HintingConfig::new(
            HintingMode::Light,
        ).with_strength(f32::NAN);

        assert!(
            HintingKey::new(&config, 16.0)
                .is_none()
        );
    }

    #[test]
    fn reconstruct_hinting_configuration() {
        let original = HintingConfig::new(
            HintingMode::Strong,
        )
        .with_strength(0.8)
        .with_max_size(32.0)
        .with_alignment_threshold(0.4);

        let key =
            HintingKey::new(&original, 16.0)
                .unwrap();

        assert_eq!(key.config(), original);
    }

    // -------------------------------------------------
    // VARIANTES DE RASTERIZACIÓN
    // -------------------------------------------------

    #[test]
    fn cache_quality_variants_independently() {
        let mut cache = GlyphCache::default();

        for quality in [
            RasterQuality::Low,
            RasterQuality::Balanced,
            RasterQuality::High,
            RasterQuality::Ultra,
        ] {
            let key = configured_key(
                1,
                quality,
                SubpixelOffset::ZERO,
                HintingMode::None,
            );

            assert!(
                cache.insert(key, create_glyph(1))
            );
        }

        assert_eq!(cache.len(), 4);

        assert_eq!(
            cache.variant_count(
                FontId(1),
                GlyphId(1),
            ),
            4,
        );
    }

    #[test]
    fn cache_subpixel_variants_independently() {
        let mut cache = GlyphCache::default();

        for x in 0..4 {
            for y in 0..4 {
                let key = configured_key(
                    1,
                    RasterQuality::High,
                    SubpixelOffset::new(x, y)
                        .unwrap(),
                    HintingMode::None,
                );

                assert!(
                    cache.insert(
                        key,
                        create_glyph(1),
                    )
                );
            }
        }

        assert_eq!(cache.len(), 16);
    }

    #[test]
    fn remove_all_glyph_variants() {
        let mut cache = GlyphCache::default();

        for quality in [
            RasterQuality::High,
            RasterQuality::Ultra,
        ] {
            let key = configured_key(
                1,
                quality,
                SubpixelOffset::ZERO,
                HintingMode::None,
            );

            cache.insert(key, create_glyph(1));
        }

        cache.insert(
            create_key(2),
            create_glyph(2),
        );

        cache.remove_glyph(
            FontId(1),
            GlyphId(1),
        );

        assert_eq!(cache.len(), 1);

        assert!(cache.contains(&create_key(2)));
    }

    #[test]
    fn remove_quality_variants() {
        let mut cache = GlyphCache::default();

        let high = configured_key(
            1,
            RasterQuality::High,
            SubpixelOffset::ZERO,
            HintingMode::None,
        );

        let ultra = configured_key(
            1,
            RasterQuality::Ultra,
            SubpixelOffset::ZERO,
            HintingMode::None,
        );

        cache.insert(high, create_glyph(1));
        cache.insert(ultra, create_glyph(1));

        cache.remove_quality(RasterQuality::Ultra);

        assert!(cache.contains(&high));
        assert!(!cache.contains(&ultra));

        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn remove_font_with_variants() {
        let mut cache = GlyphCache::default();

        for phase in 0..4 {
            let key = configured_key(
                1,
                RasterQuality::High,
                SubpixelOffset::new(phase, 0)
                    .unwrap(),
                HintingMode::None,
            );

            cache.insert(key, create_glyph(1));
        }

        let other_font = GlyphKey::new(
            FontId(2),
            GlyphId(1),
            16.0,
        ).unwrap();

        cache.insert(
            other_font,
            create_glyph(1),
        );

        cache.remove_font(FontId(1));

        assert_eq!(cache.len(), 1);
        assert!(cache.contains(&other_font));
    }

    // -------------------------------------------------
    // MEMORIA Y ESTADÍSTICAS
    // -------------------------------------------------

    #[test]
    fn replacing_entry_preserves_memory_usage() {
        let mut cache = GlyphCache::default();

        let key = create_key(1);

        cache.insert(key, create_glyph(1));

        let before = cache.used_bytes();

        cache.insert(key, create_glyph(1));

        assert_eq!(cache.used_bytes(), before);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn reject_mismatched_glyph_id() {
        let mut cache = GlyphCache::default();

        assert!(!cache.insert(
            create_key(1),
            create_glyph(2),
        ));

        assert!(cache.is_empty());
    }

    #[test]
    fn reduce_cache_memory_limit() {
        let mut cache = GlyphCache::default();

        cache.insert(
            create_key(1),
            create_glyph(1),
        );

        cache.insert(
            create_key(2),
            create_glyph(2),
        );

        cache.set_max_bytes(0);

        assert!(cache.is_empty());
        assert_eq!(cache.used_bytes(), 0);
        assert_eq!(cache.stats().evictions, 2);
    }

    #[test]
    fn peek_does_not_modify_statistics() {
        let mut cache = GlyphCache::default();

        let key = create_key(1);

        cache.insert(key, create_glyph(1));

        assert!(cache.peek(&key).is_some());
        assert_eq!(cache.stats().hits, 0);
        assert_eq!(cache.stats().misses, 0);
    }

    #[test]
    fn cache_statistics_rates() {
        let mut cache = GlyphCache::default();

        cache.insert(
            create_key(1),
            create_glyph(1),
        );

        cache.get(&create_key(1));
        cache.get(&create_key(2));

        let stats = cache.stats();

        assert_eq!(stats.hit_rate(), 0.5);
        assert_eq!(stats.miss_rate(), 0.5);
        assert!(stats.memory_usage() > 0.0);
    }

    #[test]
    fn clock_rebase_preserves_lru() {
        let bytes = GlyphCache::entry_bytes(
            &create_glyph(1),
        );

        let mut cache =
            GlyphCache::new(bytes * 2);

        let first = create_key(1);
        let second = create_key(2);
        let third = create_key(3);

        cache.insert(first, create_glyph(1));
        cache.insert(second, create_glyph(2));

        cache.clock = u64::MAX;

        cache.get(&first);

        cache.insert(third, create_glyph(3));

        assert!(cache.contains(&first));
        assert!(!cache.contains(&second));
        assert!(cache.contains(&third));
    }
}