//! Contrato de backend de renderizado.
//!
//! El compositor emite una `DisplayList` agnóstica; un backend
//! la ejecuta. El contrato no asume framebuffer RGB compartido:
//! la preparación/finalización del frame, el redimensionado y la
//! ejecución son del backend; la lectura de píxeles es una
//! capacidad opcional (`pixels()` devuelve `None` en un backend
//! sin framebuffer CPU accesible, caso futuro de GPU) y la
//! tipografía sigue siendo responsabilidad del `FontManager`
//! persistente que `Frame` presta a cada ejecución. Es interno
//! (`pub(super)`): la API pública del motor no cambia.

use std::io::{self, Write};
use std::time::Duration;

use crate::Color;
use crate::typography::{FontManager, FontManagerError};

use super::commands::DrawCommand;

pub(super) mod cpu;

pub(super) use cpu::CpuBackend;

/// Ejecutor de DisplayLists contra un objetivo concreto.
pub(super) trait RenderBackend {
    /// Nombre estable del backend (diagnósticos y tests).
    fn name(&self) -> &'static str;

    /// Prepara el frame (resetea estado transitorio, p. ej. la
    /// pila de clips). No toca píxeles: el borrado es un comando.
    fn begin_frame(&mut self);

    /// Ejecuta los comandos en orden, prestando el `FontManager`
    /// persistente solo para componer/rasterizar texto.
    fn execute(
        &mut self,
        commands: &[DrawCommand<'_>],
        fonts: &mut FontManager,
    ) -> Result<(), FontManagerError>;

    /// Cierra el frame (en CPU no hay presentación diferida:
    /// el framebuffer queda listo al terminar `execute`).
    fn finish_frame(&mut self);

    /// Duración de rasterización del último `execute`.
    fn last_raster_duration(&self) -> Duration;

    /// Redimensiona como `Surface` (validación incluida).
    fn resize_with_density(&mut self, width: usize, height: usize, density: f32) -> io::Result<()>;

    /// Redimensiona por tamaño físico exacto (ver `Surface`).
    fn resize_physical_with_density(
        &mut self,
        physical_width: usize,
        physical_height: usize,
        density: f32,
    ) -> io::Result<()>;

    /// Dimensiones lógicas vigentes.
    fn dimensions(&self) -> (usize, usize);

    /// Dimensiones físicas del objetivo.
    fn pixel_dimensions(&self) -> (usize, usize);

    /// Densidad física vigente.
    fn density(&self) -> f32;

    /// Color de fondo del objetivo (para el comando Clear inicial).
    fn background_color(&self) -> Color;

    /// Píxeles accesibles desde CPU, si el backend los expone.
    fn pixels(&self) -> Option<&[Color]>;

    /// Exporta el objetivo como PPM (solo backends con píxeles).
    fn write_ppm(&self, output: &mut dyn Write) -> io::Result<()>;

    /// Presenta el objetivo en terminal ANSI (idem).
    fn write_terminal(&self, output: &mut dyn Write) -> io::Result<()>;
}
