//! Render backend contract.
//!
//! The compositor emits an agnostic `DisplayList`; a backend
//! executes it. The contract does not assume a shared RGB
//! framebuffer: frame preparation/finalization, resizing and
//! execution belong to the backend; pixel readback is an
//! optional capability (`pixels()` returns `None` on a backend
//! without a CPU-accessible framebuffer, the future-GPU case)
//! and typography stays with the persistent `FontManager` that
//! `Frame` lends to each execution. Internal (`pub(super)`):
//! the engine's public API does not change.

use std::io::{self, Write};
use std::time::Duration;

use crate::Color;
use crate::typography::{FontManager, FontManagerError};

use super::commands::DrawCommand;
use super::frame::GpuInfo;

pub(super) mod cpu;

#[cfg(feature = "vulkan")]
pub(super) mod gpu;

pub(super) use cpu::CpuBackend;
#[cfg(feature = "vulkan")]
pub(super) use gpu::GpuBackend;

/// Which backend a frame should use. `Auto` currently means
/// CPU: the Phase-05A GPU backend only supports a subset of
/// operations, and Auto must never silently degrade a frame,
/// so it selects GPU only once parity is sufficient.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackendPreference {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

/// Executor of DisplayLists against a concrete target.
pub(super) trait RenderBackend {
    /// Stable backend name (diagnostics and tests).
    fn name(&self) -> &'static str;

    /// Prepares the frame (resets transient state, e.g. the
    /// clip stack). Does not touch pixels: clearing is a command.
    fn begin_frame(&mut self);

    /// Executes the commands in order, lending the persistent
    /// `FontManager` only to shape/rasterize text.
    fn execute(
        &mut self,
        commands: &[DrawCommand<'_>],
        fonts: &mut FontManager,
    ) -> Result<(), FontManagerError>;

    /// Closes the frame (on CPU there is no deferred
    /// presentation: the framebuffer is ready when `execute` ends).
    fn finish_frame(&mut self);

    /// Rasterization duration of the last `execute`.
    fn last_raster_duration(&self) -> Duration;

    /// GPU facts for diagnostics (all-default on CPU).
    fn gpu_info(&self) -> GpuInfo {
        GpuInfo::default()
    }

    /// Layer/compositing counters of the last frame
    /// (diagnostics). Default: all zero (backend without
    /// intermediate-surface support).
    fn layer_stats(&self) -> super::composition::LayerStats {
        super::composition::LayerStats::default()
    }

    /// Resizes like `Surface` (validation included).
    fn resize_with_density(&mut self, width: usize, height: usize, density: f32) -> io::Result<()>;

    /// Resizes by exact physical size (see `Surface`).
    fn resize_physical_with_density(
        &mut self,
        physical_width: usize,
        physical_height: usize,
        density: f32,
    ) -> io::Result<()>;

    /// Current logical dimensions.
    fn dimensions(&self) -> (usize, usize);

    /// Physical dimensions of the target.
    fn pixel_dimensions(&self) -> (usize, usize);

    /// Current physical density.
    fn density(&self) -> f32;

    /// Target background color (for the initial Clear command).
    fn background_color(&self) -> Color;

    /// CPU-accessible pixels, if the backend exposes them.
    fn pixels(&self) -> Option<&[Color]>;

    /// Exports the target as PPM (pixel-exposing backends only).
    fn write_ppm(&self, output: &mut dyn Write) -> io::Result<()>;

    /// Presents the target on an ANSI terminal (idem).
    fn write_terminal(&self, output: &mut dyn Write) -> io::Result<()>;
}
