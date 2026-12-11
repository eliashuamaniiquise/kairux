/// Niveles de calidad del rasterizado tipográfico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RasterQuality {
    Low,
    Balanced,

    #[default]
    High,

    Ultra,
}

impl RasterQuality {
    /// Cantidad de muestras por eje.
    pub const fn samples(self) -> usize {
        match self {
            Self::Low => 2,
            Self::Balanced => 4,
            Self::High => 8,
            Self::Ultra => 16,
        }
    }

    /// Cantidad total de muestras por píxel.
    pub const fn samples_per_pixel(self) -> usize {
        self.samples() * self.samples()
    }

    /// Tolerancia geométrica de las curvas Bézier,
    /// expresada en píxeles físicos.
    pub const fn curve_tolerance(self) -> f32 {
        match self {
            Self::Low => 0.25,
            Self::Balanced => 0.125,
            Self::High => 0.03125,
            Self::Ultra => 0.015625,
        }
    }

    /// Profundidad máxima de subdivisión de curvas.
    pub const fn max_curve_depth(self) -> usize {
        match self {
            Self::Low => 8,
            Self::Balanced => 12,
            Self::High => 16,
            Self::Ultra => 18,
        }
    }

    /// Nombre del nivel de calidad.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Balanced => "Balanced",
            Self::High => "High",
            Self::Ultra => "Ultra",
        }
    }
}

impl std::fmt::Display for RasterQuality {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Configuración del rasterizador tipográfico.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct RasterConfig {
    quality: RasterQuality,
}

impl RasterConfig {
    pub const fn new(quality: RasterQuality) -> Self {
        Self { quality }
    }

    pub const fn quality(&self) -> RasterQuality {
        self.quality
    }

    pub const fn samples(&self) -> usize {
        self.quality.samples()
    }

    pub const fn samples_per_pixel(&self) -> usize {
        self.quality.samples_per_pixel()
    }

    pub const fn curve_tolerance(&self) -> f32 {
        self.quality.curve_tolerance()
    }

    pub const fn max_curve_depth(&self) -> usize {
        self.quality.max_curve_depth()
    }

    pub fn set_quality(&mut self, quality: RasterQuality) {
        self.quality = quality;
    }

    pub const fn with_quality(
        mut self,
        quality: RasterQuality,
    ) -> Self {
        self.quality = quality;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_quality_is_high() {
        assert_eq!(
            RasterQuality::default(),
            RasterQuality::High,
        );
    }

    #[test]
    fn quality_sample_counts() {
        assert_eq!(RasterQuality::Low.samples(), 2);
        assert_eq!(RasterQuality::Balanced.samples(), 4);
        assert_eq!(RasterQuality::High.samples(), 8);
        assert_eq!(RasterQuality::Ultra.samples(), 16);
    }

    #[test]
    fn samples_per_pixel_are_correct() {
        assert_eq!(
            RasterQuality::Low.samples_per_pixel(),
            4,
        );

        assert_eq!(
            RasterQuality::Balanced.samples_per_pixel(),
            16,
        );

        assert_eq!(
            RasterQuality::High.samples_per_pixel(),
            64,
        );

        assert_eq!(
            RasterQuality::Ultra.samples_per_pixel(),
            256,
        );
    }

    #[test]
    fn curve_precision_increases_with_quality() {
        let qualities = [
            RasterQuality::Low,
            RasterQuality::Balanced,
            RasterQuality::High,
            RasterQuality::Ultra,
        ];

        for pair in qualities.windows(2) {
            assert!(
                pair[0].curve_tolerance()
                    > pair[1].curve_tolerance()
            );
        }
    }

    #[test]
    fn curve_depth_increases_with_quality() {
        let qualities = [
            RasterQuality::Low,
            RasterQuality::Balanced,
            RasterQuality::High,
            RasterQuality::Ultra,
        ];

        for pair in qualities.windows(2) {
            assert!(
                pair[0].max_curve_depth()
                    < pair[1].max_curve_depth()
            );
        }
    }

    #[test]
    fn default_config() {
        let config = RasterConfig::default();

        assert_eq!(
            config.quality(),
            RasterQuality::High,
        );

        assert_eq!(config.samples(), 8);
    }

    #[test]
    fn change_quality() {
        let mut config = RasterConfig::default();

        config.set_quality(RasterQuality::Ultra);

        assert_eq!(
            config.quality(),
            RasterQuality::Ultra,
        );

        assert_eq!(config.samples_per_pixel(), 256);
    }

    #[test]
    fn builder_quality() {
        let config = RasterConfig::new(RasterQuality::Low)
            .with_quality(RasterQuality::Balanced);

        assert_eq!(
            config.quality(),
            RasterQuality::Balanced,
        );
    }
}