/// Cantidad de posiciones fraccionarias por píxel.
pub const SUBPIXEL_STEPS: u8 = 4;

/// Fase subpíxel cuantizada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SubpixelOffset {
    x: u8,
    y: u8,
}

impl SubpixelOffset {
    pub const ZERO: Self = Self {
        x: 0,
        y: 0,
    };

    pub const fn new(x: u8, y: u8) -> Option<Self> {
        if x >= SUBPIXEL_STEPS || y >= SUBPIXEL_STEPS {
            return None;
        }

        Some(Self { x, y })
    }

    pub const fn x_index(self) -> u8 {
        self.x
    }

    pub const fn y_index(self) -> u8 {
        self.y
    }

    pub fn x(self) -> f32 {
        f32::from(self.x) / f32::from(SUBPIXEL_STEPS)
    }

    pub fn y(self) -> f32 {
        f32::from(self.y) / f32::from(SUBPIXEL_STEPS)
    }

    pub const fn is_zero(self) -> bool {
        self.x == 0 && self.y == 0
    }
}

/// Posición física dividida en una parte entera
/// y un desplazamiento subpíxel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubpixelPosition {
    pub x: i32,
    pub y: i32,
    pub offset: SubpixelOffset,
}

impl SubpixelPosition {
    pub fn new(x: f32, y: f32) -> Option<Self> {
        let (integer_x, fraction_x) = Self::split(x)?;
        let (integer_y, fraction_y) = Self::split(y)?;

        Some(Self {
            x: integer_x,
            y: integer_y,

            offset: SubpixelOffset::new(
                fraction_x,
                fraction_y,
            )?,
        })
    }

    /// Cuantiza una coordenada al subpíxel más cercano.
    fn split(value: f32) -> Option<(i32, u8)> {
        if !value.is_finite() {
            return None;
        }

        let steps = f64::from(SUBPIXEL_STEPS);

        let quantized =
            (f64::from(value) * steps).round();

        let integer =
            (quantized / steps).floor();

        if integer < f64::from(i32::MIN)
            || integer > f64::from(i32::MAX)
        {
            return None;
        }

        let fraction =
            (quantized - integer * steps) as u8;

        Some((integer as i32, fraction))
    }

    /// Reconstruye la coordenada horizontal cuantizada.
    pub fn physical_x(self) -> f64 {
        f64::from(self.x)
            + f64::from(self.offset.x())
    }

    /// Reconstruye la coordenada vertical cuantizada.
    pub fn physical_y(self) -> f64 {
        f64::from(self.y)
            + f64::from(self.offset.y())
    }

    /// Convierte coordenadas lógicas en físicas.
    pub fn from_logical(
        x: f32,
        y: f32,
        density: f32,
    ) -> Option<Self> {
        if !density.is_finite() || density <= 0.0 {
            return None;
        }

        Self::new(
            x * density,
            y * density,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_offset() {
        let offset = SubpixelOffset::ZERO;

        assert!(offset.is_zero());
        assert_eq!(offset.x(), 0.0);
        assert_eq!(offset.y(), 0.0);
    }

    #[test]
    fn valid_subpixel_offsets() {
        let offset = SubpixelOffset::new(1, 3).unwrap();

        assert_eq!(offset.x(), 0.25);
        assert_eq!(offset.y(), 0.75);
    }

    #[test]
    fn reject_invalid_offsets() {
        assert!(SubpixelOffset::new(4, 0).is_none());
        assert!(SubpixelOffset::new(0, 4).is_none());
    }

    #[test]
    fn split_fractional_position() {
        let position =
            SubpixelPosition::new(10.25, 20.75).unwrap();

        assert_eq!(position.x, 10);
        assert_eq!(position.y, 20);

        assert_eq!(position.offset.x(), 0.25);
        assert_eq!(position.offset.y(), 0.75);
    }

    #[test]
    fn round_to_nearest_subpixel() {
        let position =
            SubpixelPosition::new(10.30, 20.60).unwrap();

        assert_eq!(position.physical_x(), 10.25);
        assert_eq!(position.physical_y(), 20.50);
    }

    #[test]
    fn carry_to_next_pixel() {
        let position =
            SubpixelPosition::new(10.95, 20.99).unwrap();

        assert_eq!(position.x, 11);
        assert_eq!(position.y, 21);

        assert!(position.offset.is_zero());
    }

    #[test]
    fn negative_coordinates() {
        let position =
            SubpixelPosition::new(-0.25, -1.75).unwrap();

        assert_eq!(position.x, -1);
        assert_eq!(position.y, -2);

        assert_eq!(position.offset.x(), 0.75);
        assert_eq!(position.offset.y(), 0.25);

        assert_eq!(position.physical_x(), -0.25);
        assert_eq!(position.physical_y(), -1.75);
    }

    #[test]
    fn reject_invalid_coordinates() {
        assert!(
            SubpixelPosition::new(f32::NAN, 0.0)
                .is_none()
        );

        assert!(
            SubpixelPosition::new(0.0, f32::INFINITY)
                .is_none()
        );

        assert!(
            SubpixelPosition::new(f32::MAX, 0.0)
                .is_none()
        );
    }

    #[test]
    fn logical_to_physical_position() {
        let position = SubpixelPosition::from_logical(
            10.125,
            20.25,
            2.0,
        ).unwrap();

        assert_eq!(position.physical_x(), 20.25);
        assert_eq!(position.physical_y(), 40.50);
    }

    #[test]
    fn reject_invalid_density() {
        for density in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(
                SubpixelPosition::from_logical(
                    10.0,
                    20.0,
                    density,
                ).is_none()
            );
        }
    }
}