//! Typed visual effects for layers: the options a `save_layer`
//! carries and the masks a layer can be composited through.
//!
//! Application order at layer end (DisplayList / CPU backend):
//! content is rendered into the layer surface, then its filter
//! runs (blur or drop shadow), then the opacity mask multiplies
//! the result, then group opacity scales it, and finally the
//! layer blends onto its parent with `blend_mode`. Backdrop
//! blur is deliberately NOT a layer filter: it operates on the
//! already-drawn content behind a region and travels as its own
//! command (`DrawBackdropBlur`, see the Canvas API).

use crate::core::color::{BlendMode, ColorA};
use crate::core::paint::{Brush, GradientStop, Paint};
use crate::core::vector::{Path, Point, Transform2D, Vector};

/// Filter applied to a finished layer surface, in place, before
/// masking/opacity/compositing. Sigmas and offsets are logical
/// pixels (scaled by density at execution).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageFilter {
    /// Separable Gaussian blur over premultiplied channels.
    /// `sigma <= 0` (or non-finite) is a no-op.
    GaussianBlur { sigma: f32 },
    /// Colored silhouette of the layer content, offset, spread
    /// (alpha dilation) and blurred, composited *behind* the
    /// content inside the same layer surface.
    DropShadow {
        color: ColorA,
        offset: Vector,
        blur_sigma: f32,
        spread: f32,
    },
}

impl ImageFilter {
    pub fn is_finite(self) -> bool {
        match self {
            ImageFilter::GaussianBlur { sigma } => sigma.is_finite(),
            ImageFilter::DropShadow {
                offset,
                blur_sigma,
                spread,
                ..
            } => offset.is_finite() && blur_sigma.is_finite() && spread.is_finite(),
        }
    }

    /// Extra logical margin (left, top, right, bottom) the layer
    /// bounds need so the filter never clips its own output.
    pub fn margin(self) -> (f32, f32, f32, f32) {
        match self {
            ImageFilter::GaussianBlur { sigma } => {
                let m = (3.0 * sigma.max(0.0)).ceil();
                (m, m, m, m)
            }
            ImageFilter::DropShadow {
                offset,
                blur_sigma,
                spread,
                ..
            } => {
                let blur = (3.0 * blur_sigma.max(0.0)).ceil();
                let grow = blur + spread.max(0.0).ceil();
                (
                    grow + (-offset.x).max(0.0),
                    grow + (-offset.y).max(0.0),
                    grow + offset.x.max(0.0),
                    grow + offset.y.max(0.0),
                )
            }
        }
    }
}

/// Options for one offscreen layer (see `PaintSink::save_layer`).
/// Defaults are the identity layer: opaque, SourceOver, no filter
/// (a plain group — still useful for group opacity semantics).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerOptions {
    /// Group opacity multiplier applied once to the finished
    /// layer (not per command inside it).
    pub opacity: u8,
    /// How the finished layer blends onto its parent.
    pub blend_mode: BlendMode,
    /// Optional post filter on the layer surface.
    pub filter: Option<ImageFilter>,
}

impl Default for LayerOptions {
    fn default() -> Self {
        Self {
            opacity: 255,
            blend_mode: BlendMode::SourceOver,
            filter: None,
        }
    }
}

impl LayerOptions {
    pub fn with_opacity(mut self, opacity: u8) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn with_blend_mode(mut self, blend_mode: BlendMode) -> Self {
        self.blend_mode = blend_mode;
        self
    }

    pub fn with_filter(mut self, filter: ImageFilter) -> Self {
        self.filter = Some(filter);
        self
    }

    pub fn is_finite(self) -> bool {
        self.filter.is_none_or(|filter| filter.is_finite())
    }

    /// True when the layer needs no offscreen pass at all
    /// (opaque, SourceOver, unfiltered): emitters may skip it.
    pub fn is_identity(self) -> bool {
        self.opacity == 255 && self.blend_mode == BlendMode::SourceOver && self.filter.is_none()
    }
}

/// Alpha mask applied to a whole layer at composite time.
/// The mask factor multiplies each finished pixel's alpha
/// exactly once (through its premultiplied channels).
#[derive(Clone, Debug)]
pub enum OpacityMask {
    /// Gradient alpha: the paint (in local space) sampled per
    /// point through the inverse of `transform`, which maps
    /// local space to device logical space (KMF.3, MAT-06).
    /// Use the constructors below (identity transform: the
    /// paint is already in device logical space).
    Gradient(Paint, Transform2D),
    /// Path coverage (flattened and rasterized by the backend,
    /// bounded like a fill; the transform maps the path's local
    /// space to device logical space).
    Path(Path, Transform2D),
}

impl OpacityMask {
    /// Vertical/horizontal fade from `from` to `to` through the
    /// given stops (sorted/clamped like gradient brushes).
    pub fn linear_gradient(from: Point, to: Point, stops: Vec<GradientStop>) -> Self {
        Self::Gradient(
            Paint {
                brush: Brush::linear_multi(from, to, stops),
                ..Paint::default()
            },
            Transform2D::IDENTITY,
        )
    }

    /// Radial fade around `center`, reaching the last stop at
    /// `radius` logical pixels.
    pub fn radial_gradient(center: Point, radius: f32, stops: Vec<GradientStop>) -> Self {
        Self::Gradient(
            Paint {
                brush: Brush::radial(center, radius, stops),
                ..Paint::default()
            },
            Transform2D::IDENTITY,
        )
    }

    /// Coverage of a path used as the mask shape.
    pub fn path(path: Path, transform: Transform2D) -> Self {
        Self::Path(path, transform)
    }

    /// Mask alpha at a device logical point. Gradient masks
    /// answer analytically; path masks are rasterized by the
    /// backend and report opaque here (their coverage comes
    /// from the mask surface, not from sampling).
    pub fn sample_alpha(&self, point: Point) -> u8 {
        match self {
            OpacityMask::Gradient(paint, transform) => match transform.inverse() {
                Some(inverse) => paint.sample_alpha(inverse.map_point(point)),
                // Singular transform: documented fallback to
                // sampling the local paint at the device point.
                None => paint.sample_alpha(point),
            },
            OpacityMask::Path(..) => 255,
        }
    }
}
