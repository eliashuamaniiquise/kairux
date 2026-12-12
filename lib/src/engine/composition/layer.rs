//! State of one open offscreen layer.

use crate::core::LayerOptions;

use super::super::effects::mask::MaskEntry;
use super::super::surface::RgbaSurface;

/// One open layer: its offscreen surface (physical pixels,
/// transparent-cleared; `None` for a degenerate empty layer),
/// the device-physical origin of its pixel (0, 0), the
/// clip-stack depth at `BeginLayer` (ending the layer
/// truncates clips pushed inside it), and the opacity mask
/// captured when the layer opened.
pub(crate) struct LayerState {
    pub(crate) surface: Option<RgbaSurface>,
    pub(crate) origin_x: i64,
    pub(crate) origin_y: i64,
    pub(crate) options: LayerOptions,
    pub(crate) clip_depth: usize,
    pub(crate) mask: Option<MaskEntry>,
}
