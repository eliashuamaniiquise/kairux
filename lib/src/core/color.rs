/// Color RGB de 8 bits por canal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

impl Color {
    /// Mezcla dos colores RGB con una cobertura de 0 a 255.
    pub fn mix(self, overlay: Self, coverage: u8) -> Self {
        let coverage = u16::from(coverage);
        let channel = |from, to| {
            ((u16::from(from) * (255 - coverage) + u16::from(to) * coverage + 127) / 255) as u8
        };
        Self(
            channel(self.0, overlay.0),
            channel(self.1, overlay.1),
            channel(self.2, overlay.2),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_endpoints_and_midpoint() {
        let bg = Color(10, 20, 30);
        let fg = Color(200, 210, 220);
        assert_eq!(bg.mix(fg, 0), bg);
        assert_eq!(bg.mix(fg, 255), fg);
        assert_eq!(
            Color(0, 0, 0).mix(Color(255, 255, 255), 128),
            Color(128, 128, 128)
        );
        assert_eq!(bg.mix(bg, 77), bg);
    }
}
