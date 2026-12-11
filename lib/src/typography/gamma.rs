use std::sync::OnceLock;

/// Espacio utilizado durante la composición de colores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GammaMode {
    /// Mezcla directa de canales sRGB.
    Srgb,

    /// Composición en espacio de luz lineal.
    #[default]
    Linear,
}

const LINEAR_LEVELS: usize = 4096;

/// Tablas de conversión entre sRGB y luz lineal.
struct GammaTables {
    to_linear: [f32; 256],
    to_srgb: [u8; LINEAR_LEVELS],
}

static TABLES: OnceLock<GammaTables> = OnceLock::new();

impl GammaTables {
    fn new() -> Self {
        let to_linear = std::array::from_fn(|index| {
            let value = index as f32 / 255.0;

            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });

        let to_srgb = std::array::from_fn(|index| {
            let value =
                index as f32 / (LINEAR_LEVELS - 1) as f32;

            let encoded = if value <= 0.0031308 {
                value * 12.92
            } else {
                1.055 * value.powf(1.0 / 2.4) - 0.055
            };

            (encoded * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8
        });

        Self {
            to_linear,
            to_srgb,
        }
    }

    fn global() -> &'static Self {
        TABLES.get_or_init(Self::new)
    }
}

/// Compositor de colores del sistema tipográfico.
pub struct Gamma;

impl Gamma {
    /// Inicializa anticipadamente las tablas de conversión.
    pub fn initialize() {
        GammaTables::global();
    }

    /// Convierte un canal sRGB a intensidad lineal.
    pub fn srgb_to_linear(value: u8) -> f32 {
        GammaTables::global().to_linear[value as usize]
    }

    /// Convierte una intensidad lineal a sRGB.
    pub fn linear_to_srgb(value: f32) -> u8 {
        let index = (
            value.clamp(0.0, 1.0)
                * (LINEAR_LEVELS - 1) as f32
        ).round() as usize;

        GammaTables::global().to_srgb[index]
    }

    /// Mezcla dos canales utilizando una máscara
    /// de cobertura de 0 a 255.
    pub fn blend_channel(
        background: u8,
        foreground: u8,
        coverage: u8,
        mode: GammaMode,
    ) -> u8 {
        if coverage == 0 {
            return background;
        }

        if coverage == 255 {
            return foreground;
        }

        if background == foreground {
            return background;
        }

        match mode {
            GammaMode::Srgb => {
                let alpha = u16::from(coverage);

                (
                    (
                        u16::from(background) * (255 - alpha)
                        + u16::from(foreground) * alpha
                        + 127
                    ) / 255
                ) as u8
            }

            GammaMode::Linear => {
                let alpha = f32::from(coverage) / 255.0;

                let background =
                    Self::srgb_to_linear(background);

                let foreground =
                    Self::srgb_to_linear(foreground);

                let result =
                    background * (1.0 - alpha)
                    + foreground * alpha;

                Self::linear_to_srgb(result)
            }
        }
    }

    /// Mezcla dos colores RGB.
    pub fn blend_rgb(
        background: [u8; 3],
        foreground: [u8; 3],
        coverage: u8,
        mode: GammaMode,
    ) -> [u8; 3] {
        std::array::from_fn(|channel| {
            Self::blend_channel(
                background[channel],
                foreground[channel],
                coverage,
                mode,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_gamma_mode() {
        assert_eq!(
            GammaMode::default(),
            GammaMode::Linear,
        );
    }

    #[test]
    fn black_and_white_conversion() {
        assert_eq!(Gamma::srgb_to_linear(0), 0.0);
        assert_eq!(Gamma::srgb_to_linear(255), 1.0);

        assert_eq!(Gamma::linear_to_srgb(0.0), 0);
        assert_eq!(Gamma::linear_to_srgb(1.0), 255);
    }

    #[test]
    fn zero_coverage_preserves_background() {
        for mode in [GammaMode::Srgb, GammaMode::Linear] {
            assert_eq!(
                Gamma::blend_channel(30, 200, 0, mode),
                30,
            );
        }
    }

    #[test]
    fn full_coverage_preserves_foreground() {
        for mode in [GammaMode::Srgb, GammaMode::Linear] {
            assert_eq!(
                Gamma::blend_channel(30, 200, 255, mode),
                200,
            );
        }
    }

    #[test]
    fn srgb_midpoint() {
        assert_eq!(
            Gamma::blend_channel(
                0,
                255,
                128,
                GammaMode::Srgb,
            ),
            128,
        );
    }

    #[test]
    fn linear_midpoint() {
        let value = Gamma::blend_channel(
            0,
            255,
            128,
            GammaMode::Linear,
        );

        assert!((187..=189).contains(&value));
    }

    #[test]
    fn preserve_identical_colors() {
        for value in 0..=255 {
            assert_eq!(
                Gamma::blend_channel(
                    value,
                    value,
                    128,
                    GammaMode::Linear,
                ),
                value,
            );
        }
    }

    #[test]
    fn color_roundtrip() {
        for value in 0..=255 {
            let linear = Gamma::srgb_to_linear(value);
            let result = Gamma::linear_to_srgb(linear);

            assert!(value.abs_diff(result) <= 1);
        }
    }

    #[test]
    fn blend_rgb_channels() {
        let result = Gamma::blend_rgb(
            [0, 0, 0],
            [255, 0, 0],
            128,
            GammaMode::Linear,
        );

        assert!((187..=189).contains(&result[0]));
        assert_eq!(result[1], 0);
        assert_eq!(result[2], 0);
    }

    #[test]
    fn coverage_is_monotonic() {
        let mut previous = 0;

        for coverage in 0..=255 {
            let current = Gamma::blend_channel(
                0,
                255,
                coverage,
                GammaMode::Linear,
            );

            assert!(current >= previous);

            previous = current;
        }
    }
}