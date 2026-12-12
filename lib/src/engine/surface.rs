//! Superficie gráfica: framebuffer RGB y operaciones de bajo
//! nivel sobre píxeles.
//!
//! No conoce `View`, `Content`, layout, widgets ni el
//! `FontManager`. La mezcla gamma de máscaras tipográficas no
//! vive aquí: la aplica Painter con el modo gamma recibido.
//!
//! Coordenadas: las dimensiones lógicas son enteras (lo que
//! mide y distribuye Layout); las físicas se almacenan
//! exactas y normalmente son `round(lógica × densidad)`. Un
//! resize por dimensiones físicas conserva esas físicas
//! exactas aunque la división por la densidad no sea entera
//! (p. ej. 1080 px a 2.75× ⇒ 393 lógicos), sin obligar a la
//! ventana nativa a un tamaño artificial.
//!
//! Política de redondeo: cada extremo/borde se transforma
//! con `round(valor × densidad)` (mitades alejándose de
//! cero). Transformar ambos extremos de rectángulos
//! adyacentes garantiza bordes compartidos sin huecos ni
//! solapamientos; a densidad 1 y 2 el resultado es exacto e
//! idéntico al cálculo entero anterior.

use std::io::{self, Write};

use crate::Color;

/// Rectángulo de recorte en píxeles lógicos. Se escala a
/// físicos únicamente en el momento de pintar.
#[derive(Clone, Copy)]
pub(super) struct Clip {
    pub(super) left: usize,
    pub(super) top: usize,
    pub(super) right: usize,
    pub(super) bottom: usize,
}

impl Clip {
    /// Escala todos los bordes a píxeles físicos redondeando
    /// cada extremo por separado.
    pub(super) fn scaled_f32(self, density: f32) -> Self {
        Self {
            left: scaled_size(self.left, density),
            top: scaled_size(self.top, density),
            right: scaled_size(self.right, density),
            bottom: scaled_size(self.bottom, density),
        }
    }

    /// Limita el clip a un tamaño físico. Necesario tras escalar
    /// clips lógicos en superficies cuyas dimensiones físicas
    /// no son divisibles por la densidad (p. ej. 873 lógicos ×
    /// 2.75 redondea a 2401 > 2400 físicos exactos).
    pub(super) fn clamped(self, width: usize, height: usize) -> Self {
        Self {
            left: self.left.min(width),
            top: self.top.min(height),
            right: self.right.min(width),
            bottom: self.bottom.min(height),
        }
    }

    pub(super) fn contains(self, x: usize, y: usize) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    pub(super) fn intersect(self, x: i128, y: i128, width: usize, height: usize) -> Option<Self> {
        let left = x.max(self.left as i128);
        let top = y.max(self.top as i128);
        let right = (x + width as i128).min(self.right as i128);
        let bottom = (y + height as i128).min(self.bottom as i128);
        (left < right && top < bottom).then_some(Self {
            left: left as usize,
            top: top as usize,
            right: right as usize,
            bottom: bottom as usize,
        })
    }
}

/// Densidad máxima admitida (8×): cubre con margen cualquier
/// pantalla real (0.75×–4× en la práctica) y mantiene el
/// cálculo de dimensiones en rangos donde `f64` es exacto
/// para enteros de píxeles. El conteo total de píxeles se
/// valida además con `checked_mul` antes de reservar.
pub(super) const MAX_DENSITY: f32 = 8.0;

/// Valida una densidad fraccionaria sin modificar nada.
pub(super) fn validate_density(density: f32) -> io::Result<()> {
    if density.is_finite() && density > 0.0 && density <= MAX_DENSITY {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "densidad inválida",
        ))
    }
}

/// `round(logical × density)` con comprobación de rango.
pub(super) fn physical_dimension(logical: usize, density: f32) -> Option<usize> {
    let scaled = (logical as f64 * f64::from(density)).round();
    if scaled.is_finite() && (0.0..18446744073709551616.0).contains(&scaled) {
        Some(scaled as usize)
    } else {
        None
    }
}

/// `round(physical / density)` con comprobación de rango.
pub(super) fn logical_dimension(physical: usize, density: f32) -> Option<usize> {
    let scaled = (physical as f64 / f64::from(density)).round();
    if scaled.is_finite() && (0.0..18446744073709551616.0).contains(&scaled) {
        Some(scaled as usize)
    } else {
        None
    }
}

/// Tamaño escalado saturando a `usize::MAX` si desborda
/// (semántica de saturación de los cálculos antiguos).
pub(super) fn scaled_size(value: usize, density: f32) -> usize {
    physical_dimension(value, density).unwrap_or(usize::MAX)
}

/// Coordenada con signo escalada y redondeada.
pub(super) fn scaled_coord(value: i128, density: f32) -> i128 {
    (value as f64 * f64::from(density)).round() as i128
}

/// Búfer RGB de 8 bits por canal, en orden de filas, con
/// dimensiones lógicas enteras, dimensiones físicas exactas
/// y densidad fraccionaria.
pub(super) struct Surface {
    logical_width: usize,
    logical_height: usize,
    physical_width: usize,
    physical_height: usize,
    density: f32,
    pixels: Vec<Color>,
    background: Color,
}

impl Surface {
    pub(super) fn new(width: usize, height: usize, background: Color) -> io::Result<Self> {
        let count = Self::pixel_count(width, height)?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).map_err(io::Error::other)?;
        pixels.resize(count, background);
        Ok(Self {
            logical_width: width,
            logical_height: height,
            physical_width: width,
            physical_height: height,
            density: 1.0,
            pixels,
            background,
        })
    }

    fn pixel_count(width: usize, height: usize) -> io::Result<usize> {
        if width == 0 || height == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "superficie vacía",
            ));
        }
        width.checked_mul(height).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "superficie demasiado grande")
        })
    }

    fn too_large() -> io::Error {
        io::Error::new(io::ErrorKind::InvalidInput, "superficie demasiado grande")
    }

    /// Ajusta las dimensiones lógicas con densidad fraccionaria
    /// (validada y con el conteo físico comprobado antes de
    /// modificar la superficie actual).
    pub(super) fn resize_with_density(
        &mut self,
        width: usize,
        height: usize,
        density: f32,
    ) -> io::Result<()> {
        validate_density(density)?;
        let physical_width = physical_dimension(width, density).ok_or_else(Self::too_large)?;
        let physical_height = physical_dimension(height, density).ok_or_else(Self::too_large)?;
        self.resize_checked(width, height, physical_width, physical_height, density)
    }

    /// Ajusta por dimensiones físicas exactas (p. ej. una
    /// ventana nativa de 1080×2400 a 2.75×): las lógicas se
    /// derivan redondeando `physical / density` y pueden no
    /// reconstruir exactamente las físicas al realimentarlas.
    pub(super) fn resize_physical_with_density(
        &mut self,
        physical_width: usize,
        physical_height: usize,
        density: f32,
    ) -> io::Result<()> {
        validate_density(density)?;
        let width = logical_dimension(physical_width, density).ok_or_else(Self::too_large)?;
        let height = logical_dimension(physical_height, density).ok_or_else(Self::too_large)?;
        self.resize_checked(width, height, physical_width, physical_height, density)
    }

    fn resize_checked(
        &mut self,
        width: usize,
        height: usize,
        physical_width: usize,
        physical_height: usize,
        density: f32,
    ) -> io::Result<()> {
        // Validación de vacío sobre ambas geometrías antes de tocar nada.
        Self::pixel_count(width, height)?;
        let count = Self::pixel_count(physical_width, physical_height)?;
        if (width, height, physical_width, physical_height, density)
            == (
                self.logical_width,
                self.logical_height,
                self.physical_width,
                self.physical_height,
                self.density,
            )
        {
            return Ok(());
        }
        self.pixels
            .try_reserve(count.saturating_sub(self.pixels.len()))
            .map_err(io::Error::other)?;
        self.pixels.resize(count, self.background);
        self.pixels.fill(self.background);
        self.logical_width = width;
        self.logical_height = height;
        self.physical_width = physical_width;
        self.physical_height = physical_height;
        self.density = density;
        Ok(())
    }

    /// Dimensiones lógicas.
    pub(super) fn dimensions(&self) -> (usize, usize) {
        (self.logical_width, self.logical_height)
    }

    pub(super) fn density(&self) -> f32 {
        self.density
    }

    /// Dimensiones físicas exactas del búfer devuelto por `pixels`.
    pub(super) fn pixel_dimensions(&self) -> (usize, usize) {
        (self.physical_width, self.physical_height)
    }

    pub(super) fn pixels(&self) -> &[Color] {
        &self.pixels
    }

    pub(super) fn background(&self) -> Color {
        self.background
    }

    /// Rellena la superficie con un color dado (comando Clear
    /// del backend CPU).
    pub(super) fn fill_all(&mut self, color: Color) {
        self.pixels.fill(color);
    }

    pub(super) fn fill_pixels(&mut self, clip: Clip, color: Color) {
        for row in clip.top..clip.bottom {
            let offset = row * self.pixel_dimensions().0;
            self.pixels[offset + clip.left..offset + clip.right].fill(color);
        }
    }

    /// Mezcla un color sobre un píxel con cobertura sRGB directa.
    pub(super) fn blend(&mut self, x: usize, y: usize, color: Color, coverage: u8) {
        let width = self.pixel_dimensions().0;
        let target = &mut self.pixels[y * width + x];
        *target = target.mix(color, coverage);
    }

    /// Acceso de bajo nivel a un píxel físico; el llamador
    /// garantiza que está dentro del búfer (vía `Clip`).
    pub(super) fn pixel_mut(&mut self, x: usize, y: usize) -> &mut Color {
        let width = self.pixel_dimensions().0;
        &mut self.pixels[y * width + x]
    }

    pub(super) fn write_ppm(&self, mut output: impl Write) -> io::Result<()> {
        let (width, height) = self.pixel_dimensions();
        write!(output, "P6\n{width} {height}\n255\n")?;
        for &Color(red, green, blue) in &self.pixels {
            output.write_all(&[red, green, blue])?;
        }
        output.flush()
    }

    /// Presenta dos filas de píxeles por línea en una terminal ANSI truecolor.
    pub(super) fn write_terminal(&self, mut output: impl Write) -> io::Result<()> {
        let (width, height) = self.pixel_dimensions();
        for y in (0..height).step_by(2) {
            let mut previous = None;
            for x in 0..width {
                let Color(r, g, b) = self.pixels[y * width + x];
                let Color(br, bg, bb) = if y + 1 < height {
                    self.pixels[(y + 1) * width + x]
                } else {
                    self.background
                };
                let colors = (r, g, b, br, bg, bb);
                if previous != Some(colors) {
                    write!(output, "\x1b[38;2;{r};{g};{b};48;2;{br};{bg};{bb}m")?;
                    previous = Some(colors);
                }
                write!(output, "▀")?;
            }
            writeln!(output, "\x1b[0m")?;
        }
        output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_surface_has_logical_and_physical_dimensions() {
        let surface = Surface::new(10, 6, Color(1, 2, 3)).unwrap();
        assert_eq!(surface.dimensions(), (10, 6));
        assert_eq!(surface.pixel_dimensions(), (10, 6));
        assert_eq!(surface.density(), 1.0);
        assert_eq!(surface.pixels().len(), 60);
        assert!(surface.pixels().iter().all(|&c| c == Color(1, 2, 3)));
    }

    #[test]
    fn resize_with_density_scales_physical_buffer_once() {
        let mut surface = Surface::new(10, 6, Color(9, 9, 9)).unwrap();
        surface.resize_with_density(10, 6, 2.0).unwrap();
        assert_eq!(surface.dimensions(), (10, 6));
        assert_eq!(surface.pixel_dimensions(), (20, 12));
        assert_eq!(surface.pixels().len(), 240);

        surface.resize_with_density(4, 3, 1.0).unwrap();
        assert_eq!(surface.pixel_dimensions(), (4, 3));
        assert_eq!(surface.pixels().len(), 12);
    }

    #[test]
    fn resize_to_same_size_preserves_pixels() {
        let mut surface = Surface::new(4, 4, Color(0, 0, 0)).unwrap();
        surface.blend(1, 1, Color(255, 255, 255), 255);
        surface.resize_with_density(4, 4, 1.0).unwrap();
        assert_eq!(surface.pixels()[5], Color(255, 255, 255));
    }

    #[test]
    fn reject_invalid_dimensions_and_density() {
        assert!(Surface::new(0, 4, Color(0, 0, 0)).is_err());
        assert!(Surface::new(4, 0, Color(0, 0, 0)).is_err());
        let mut surface = Surface::new(4, 4, Color(0, 0, 0)).unwrap();
        surface.blend(1, 1, Color(255, 255, 255), 255);
        for density in [0.0, -1.0, f32::NAN, f32::INFINITY, 9.0] {
            assert!(
                surface.resize_with_density(4, 4, density).is_err(),
                "density {density} must be rejected"
            );
            assert!(surface.resize_physical_with_density(8, 8, density).is_err());
        }
        assert!(surface.resize_with_density(0, 4, 1.0).is_err());
        assert!(surface.resize_with_density(usize::MAX, 2, 1.0).is_err());
        assert!(surface.resize_physical_with_density(0, 8, 1.0).is_err());
        // Nada cambió: dimensiones, densidad y contenido intactos.
        assert_eq!(surface.dimensions(), (4, 4));
        assert_eq!(surface.pixel_dimensions(), (4, 4));
        assert_eq!(surface.density(), 1.0);
        assert_eq!(surface.pixels()[5], Color(255, 255, 255));
    }

    #[test]
    fn fractional_densities_round_physical_dimensions() {
        // (density, physical de 10×6 redondeando cada eje)
        let cases = [
            (0.75, (8, 5)),
            (1.0, (10, 6)),
            (1.25, (13, 8)),
            (1.5, (15, 9)),
            (2.0, (20, 12)),
            (2.625, (26, 16)),
            (2.75, (28, 17)),
            (3.0, (30, 18)),
            (4.0, (40, 24)),
        ];
        for (density, expected) in cases {
            let mut surface = Surface::new(10, 6, Color(0, 0, 0)).unwrap();
            surface.resize_with_density(10, 6, density).unwrap();
            assert_eq!(surface.dimensions(), (10, 6), "density {density}");
            assert_eq!(surface.pixel_dimensions(), expected, "density {density}");
            assert_eq!(surface.density(), density);
            assert_eq!(surface.pixels().len(), expected.0 * expected.1);
        }
    }

    #[test]
    fn resize_by_physical_dimensions_preserves_them_exactly() {
        // Panel físico 1080×2400 a 2.75×: lógicos derivados.
        let mut surface = Surface::new(10, 6, Color(0, 0, 0)).unwrap();
        surface
            .resize_physical_with_density(1080, 2400, 2.75)
            .unwrap();
        assert_eq!(surface.pixel_dimensions(), (1080, 2400));
        assert_eq!(surface.dimensions(), (393, 873));
        assert_eq!(surface.pixels().len(), 1080 * 2400);
    }

    #[test]
    fn density_change_with_same_physical_size_is_detected_by_state() {
        // 4×4 lógicos a 1.0 → 1.1: físicos round igual (4), la
        // densidad almacenada sí cambia (lo usa el tipográfico).
        let mut surface = Surface::new(4, 4, Color(0, 0, 0)).unwrap();
        surface.resize_with_density(4, 4, 1.1).unwrap();
        assert_eq!(surface.density(), 1.1);
        assert_eq!(surface.pixel_dimensions(), (4, 4));
    }
}
