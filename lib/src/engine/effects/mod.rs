//! CPU image filters over premultiplied surfaces: separable
//! Gaussian blur, drop shadows from coverage masks, and
//! opacity masks (gradient sampling + path rasterization).
//! All filtering runs on premultiplied channels, so blur never
//! produces dark halos around translucent content.

pub(super) mod blur;
pub(super) mod mask;
pub(super) mod shadow;
