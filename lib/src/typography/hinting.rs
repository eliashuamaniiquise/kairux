/// Modos de ajuste tipográfico a la cuadrícula física.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HintingMode {
    /// Conservar las coordenadas originales.
    None,

    /// Ajustar principalmente el eje vertical.
    #[default]
    Light,

    /// Permitir ajustes en ambos ejes.
    Normal,

    /// Aplicar ajustes más pronunciados.
    Strong,
}

impl HintingMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Light => "Light",
            Self::Normal => "Normal",
            Self::Strong => "Strong",
        }
    }
}

impl std::fmt::Display for HintingMode {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Eje de aplicación del hinting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HintAxis {
    Horizontal,
    Vertical,
}

/// Configuración del autoajuste geométrico.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HintingConfig {
    pub mode: HintingMode,

    /// Tamaño físico máximo para aplicar hinting.
    pub max_size: f32,

    /// Intensidad del ajuste entre 0.0 y 1.0.
    pub strength: f32,

    /// Distancia máxima permitida para ajustar
    /// un punto a una zona de alineación.
    pub alignment_threshold: f32,
}

impl Default for HintingConfig {
    fn default() -> Self {
        Self {
            mode: HintingMode::Light,
            max_size: 24.0,
            strength: 0.75,
            alignment_threshold: 0.5,
        }
    }
}

impl HintingConfig {
    pub fn new(mode: HintingMode) -> Self {
        Self {
            mode,
            ..Self::default()
        }
    }

    pub fn with_mode(mut self, mode: HintingMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn with_max_size(
        mut self,
        max_size: f32,
    ) -> Self {
        self.max_size = max_size;
        self
    }

    pub fn with_strength(
        mut self,
        strength: f32,
    ) -> Self {
        self.strength = strength;
        self
    }

    pub fn with_alignment_threshold(
        mut self,
        threshold: f32,
    ) -> Self {
        self.alignment_threshold = threshold;
        self
    }

    pub fn is_valid(&self) -> bool {
        self.max_size.is_finite()
            && self.max_size > 0.0
            && self.strength.is_finite()
            && (0.0..=1.0).contains(&self.strength)
            && self.alignment_threshold.is_finite()
            && (0.0..=1.0)
                .contains(&self.alignment_threshold)
    }

    pub fn is_enabled(&self, size: f32) -> bool {
        self.is_valid()
            && self.mode != HintingMode::None
            && self.strength > 0.0
            && size.is_finite()
            && size > 0.0
            && size <= self.max_size
    }
}

/// Zona geométrica de alineación tipográfica.
///
/// Las coordenadas se expresan en píxeles físicos.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AlignmentZone {
    pub position: f32,
    pub target: f32,
}

impl AlignmentZone {
    pub fn new(
        position: f32,
        target: f32,
    ) -> Option<Self> {
        if !position.is_finite()
            || !target.is_finite()
        {
            return None;
        }

        Some(Self {
            position,
            target,
        })
    }

    /// Crea una zona ajustada al píxel más cercano.
    pub fn snapped(position: f32) -> Option<Self> {
        Self::new(position, position.round())
    }

    pub fn displacement(&self) -> f32 {
        self.target - self.position
    }
}

/// Métricas tipográficas físicas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HintMetrics {
    pub ascender: f32,
    pub descender: f32,
    pub line_gap: f32,
    pub advance_x: f32,
}

impl HintMetrics {
    pub fn line_height(&self) -> f32 {
        self.ascender - self.descender + self.line_gap
    }

    pub fn is_valid(&self) -> bool {
        self.ascender.is_finite()
            && self.descender.is_finite()
            && self.line_gap.is_finite()
            && self.advance_x.is_finite()
            && self.ascender >= self.descender
            && self.advance_x >= 0.0
    }
}

/// Motor de autoajuste geométrico de Kairux.
///
/// No ejecuta bytecode TrueType.
pub struct Hinting;

impl Hinting {
    /// Ajusta una coordenada al píxel entero más cercano.
    pub fn snap(value: f32) -> f32 {
        if !value.is_finite() {
            return value;
        }

        value.round()
    }

    /// Ajusta una coordenada a una cuadrícula
    /// de medio píxel.
    pub fn snap_half(value: f32) -> f32 {
        if !value.is_finite() {
            return value;
        }

        (value * 2.0).round() * 0.5
    }

    /// Determina si un eje admite ajustes.
    pub fn supports_axis(
        mode: HintingMode,
        axis: HintAxis,
    ) -> bool {
        match mode {
            HintingMode::None => false,

            HintingMode::Light => {
                axis == HintAxis::Vertical
            }

            HintingMode::Normal
            | HintingMode::Strong => true,
        }
    }

    /// Intensidad progresiva según el tamaño físico.
    ///
    /// Reduce el efecto en tamaños grandes.
    pub fn effective_strength(
        size: f32,
        config: &HintingConfig,
    ) -> f32 {
        if !config.is_enabled(size) {
            return 0.0;
        }

        let mode_strength = match config.mode {
            HintingMode::None => 0.0,
            HintingMode::Light => 0.5,
            HintingMode::Normal => 0.75,
            HintingMode::Strong => 1.0,
        };

        let fade_start = config.max_size * 0.5;

        let size_factor = if size <= fade_start {
            1.0
        } else {
            (
                (config.max_size - size)
                    / fade_start
            ).clamp(0.0, 1.0)
        };

        config.strength
            * mode_strength
            * size_factor
    }

    /// Ajusta una coordenada cercana a una zona
    /// de alineación conocida.
    pub fn align_coordinate(
        value: f32,
        axis: HintAxis,
        size: f32,
        zones: &[AlignmentZone],
        config: &HintingConfig,
    ) -> f32 {
        if !value.is_finite()
            || !config.is_enabled(size)
            || !Self::supports_axis(config.mode, axis)
        {
            return value;
        }

        let mut nearest: Option<&AlignmentZone> = None;
        let mut distance = f32::INFINITY;

        for zone in zones {
            if !zone.position.is_finite()
                || !zone.target.is_finite()
            {
                continue;
            }

            let current_distance =
                (value - zone.position).abs();

            if current_distance < distance {
                distance = current_distance;
                nearest = Some(zone);
            }
        }

        let Some(zone) = nearest else {
            return value;
        };

        if distance > config.alignment_threshold {
            return value;
        }

        let strength =
            Self::effective_strength(size, config);

        value + zone.displacement() * strength
    }

    /// Genera zonas de alineación vertical.
    ///
    /// El sistema de coordenadas TrueType utiliza Y
    /// positiva hacia arriba.
    pub fn vertical_zones(
        ascender: f32,
        descender: f32,
        x_height: Option<f32>,
        cap_height: Option<f32>,
    ) -> Vec<AlignmentZone> {
        let mut zones = Vec::with_capacity(5);

        for position in [
            Some(0.0),
            Some(ascender),
            Some(descender),
            x_height,
            cap_height,
        ].into_iter().flatten() {
            if let Some(zone) =
                AlignmentZone::snapped(position)
            {
                zones.push(zone);
            }
        }

        zones.sort_by(|a, b| {
            a.position.total_cmp(&b.position)
        });

        zones.dedup_by(|a, b| {
            (a.position - b.position).abs() < 0.001
        });

        zones
    }

    /// Ajusta métricas verticales conservando
    /// el avance horizontal original.
    pub fn metrics(
        metrics: HintMetrics,
        size: f32,
        config: &HintingConfig,
    ) -> HintMetrics {
        if !metrics.is_valid()
            || !config.is_enabled(size)
        {
            return metrics;
        }

        let strength =
            Self::effective_strength(size, config);

        let ascender = metrics.ascender
            + (
                Self::snap(metrics.ascender)
                    - metrics.ascender
            ) * strength;

        let descender = metrics.descender
            + (
                Self::snap(metrics.descender)
                    - metrics.descender
            ) * strength;

        HintMetrics {
            ascender,
            descender,
            line_gap: metrics.line_gap,

            // Mantener la precisión del layout y kerning.
            advance_x: metrics.advance_x,
        }
    }

    /// Ajusta el grosor de un trazo identificado.
    ///
    /// El llamador debe determinar previamente
    /// que el segmento corresponde a un trazo real.
    pub fn stem_width(
        width: f32,
        size: f32,
        config: &HintingConfig,
    ) -> f32 {
        if !width.is_finite()
            || width <= 0.0
            || !config.is_enabled(size)
        {
            return width;
        }

        let target = match config.mode {
            HintingMode::None => width,

            HintingMode::Light => {
                Self::snap_half(width).max(0.5)
            }

            HintingMode::Normal
            | HintingMode::Strong => {
                Self::snap(width).max(1.0)
            }
        };

        let strength =
            Self::effective_strength(size, config);

        width + (target - width) * strength
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strong() -> HintingConfig {
        HintingConfig::new(HintingMode::Strong)
            .with_strength(1.0)
    }

    #[test]
    fn default_hinting_mode() {
        assert_eq!(
            HintingMode::default(),
            HintingMode::Light,
        );
    }

    #[test]
    fn default_configuration_is_valid() {
        assert!(HintingConfig::default().is_valid());
    }

    #[test]
    fn snap_integer_pixels() {
        assert_eq!(Hinting::snap(10.2), 10.0);
        assert_eq!(Hinting::snap(10.8), 11.0);
        assert_eq!(Hinting::snap(-2.8), -3.0);
    }

    #[test]
    fn snap_half_pixels() {
        assert_eq!(Hinting::snap_half(10.2), 10.0);
        assert_eq!(Hinting::snap_half(10.4), 10.5);
        assert_eq!(Hinting::snap_half(10.8), 11.0);
    }

    #[test]
    fn disabled_hinting() {
        let config =
            HintingConfig::new(HintingMode::None);

        assert!(!config.is_enabled(12.0));

        assert_eq!(
            Hinting::effective_strength(12.0, &config),
            0.0,
        );
    }

    #[test]
    fn disable_at_large_sizes() {
        let config = HintingConfig::default();

        assert!(config.is_enabled(12.0));
        assert!(!config.is_enabled(32.0));
        assert!(!config.is_enabled(64.0));
    }

    #[test]
    fn light_hinting_preserves_horizontal_axis() {
        assert!(
            !Hinting::supports_axis(
                HintingMode::Light,
                HintAxis::Horizontal,
            )
        );

        assert!(
            Hinting::supports_axis(
                HintingMode::Light,
                HintAxis::Vertical,
            )
        );
    }

    #[test]
    fn strong_hinting_supports_both_axes() {
        for axis in [
            HintAxis::Horizontal,
            HintAxis::Vertical,
        ] {
            assert!(
                Hinting::supports_axis(
                    HintingMode::Strong,
                    axis,
                )
            );
        }
    }

    #[test]
    fn alignment_zone_creation() {
        let zone =
            AlignmentZone::snapped(10.8).unwrap();

        assert_eq!(zone.position, 10.8);
        assert_eq!(zone.target, 11.0);
    }

    #[test]
    fn reject_invalid_alignment_zone() {
        assert!(
            AlignmentZone::new(
                f32::NAN,
                10.0,
            ).is_none()
        );

        assert!(
            AlignmentZone::snapped(
                f32::INFINITY
            ).is_none()
        );
    }

    #[test]
    fn align_nearby_coordinate() {
        let zones = [
            AlignmentZone::new(10.4, 10.0).unwrap(),
        ];

        let value = Hinting::align_coordinate(
            10.4,
            HintAxis::Vertical,
            12.0,
            &zones,
            &strong(),
        );

        assert!((value - 10.0).abs() < 0.001);
    }

    #[test]
    fn preserve_distant_coordinate() {
        let zones = [
            AlignmentZone::new(10.4, 10.0).unwrap(),
        ];

        let value = Hinting::align_coordinate(
            15.3,
            HintAxis::Vertical,
            12.0,
            &zones,
            &strong(),
        );

        assert_eq!(value, 15.3);
    }

    #[test]
    fn create_vertical_zones() {
        let zones = Hinting::vertical_zones(
            14.2,
            -3.7,
            Some(8.4),
            Some(11.7),
        );

        assert_eq!(zones.len(), 5);

        assert!(
            zones.iter().any(|zone| {
                zone.position == 0.0
                    && zone.target == 0.0
            })
        );
    }

    #[test]
    fn preserve_horizontal_advance() {
        let metrics = HintMetrics {
            ascender: 12.4,
            descender: -3.2,
            line_gap: 2.0,
            advance_x: 7.35,
        };

        let hinted = Hinting::metrics(
            metrics,
            12.0,
            &strong(),
        );

        assert_eq!(
            hinted.advance_x,
            metrics.advance_x,
        );

        assert_eq!(
            hinted.ascender,
            12.0,
        );

        assert_eq!(
            hinted.descender,
            -3.0,
        );
    }

    #[test]
    fn strength_decreases_with_size() {
        let config = strong();

        let small = Hinting::effective_strength(
            10.0,
            &config,
        );

        let large = Hinting::effective_strength(
            20.0,
            &config,
        );

        assert!(small > large);
    }

    #[test]
    fn adjust_thin_stem() {
        let value = Hinting::stem_width(
            0.8,
            12.0,
            &strong(),
        );

        assert_eq!(value, 1.0);
    }

    #[test]
    fn reject_invalid_configuration() {
        for config in [
            HintingConfig::default()
                .with_strength(-1.0),

            HintingConfig::default()
                .with_strength(2.0),

            HintingConfig::default()
                .with_max_size(0.0),

            HintingConfig::default()
                .with_max_size(f32::NAN),

            HintingConfig::default()
                .with_alignment_threshold(-0.5),
        ] {
            assert!(!config.is_valid());
            assert!(!config.is_enabled(12.0));
        }
    }
}