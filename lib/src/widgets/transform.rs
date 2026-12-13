//! `Transform` (M06.2): render-only subtree transformation.
//!
//! Layout is transparent — the child measures and arranges
//! exactly as if unwrapped — while the compositor applies the
//! accumulated affine transform (around `origin`) to painted
//! geometry, clips and hit testing. See
//! `docs/modernization/transformation-contract.md`.

use super::{BuildContext, CtxWidget, Widget};
use crate::core::{Point, Transform2D, TransformOrigin};
use crate::View;

/// A subtree rendered through an affine transform.
///
/// Setters compose in call order: the first setter applies
/// first to points, each later setter wraps the result
/// (`rotation(a).scale(s)` rotates, then scales). Use
/// [`Transform::matrix`] for an explicit matrix. Negative
/// scales mirror the subtree (hit testing stays exact via the
/// inverse transform); a zero or non-finite determinant paints
/// nothing and hit-tests nothing. Non-finite setter arguments
/// resolve to identity components at composition time.
#[derive(Clone)]
pub struct Transform {
    matrix: Transform2D,
    origin: TransformOrigin,
    child: Option<View>,
}

impl Default for Transform {
    fn default() -> Self {
        Self::new()
    }
}

impl Transform {
    pub fn new() -> Self {
        Self {
            matrix: Transform2D::IDENTITY,
            origin: TransformOrigin::Center,
            child: None,
        }
    }

    /// Composes `matrix` outside the accumulated transform.
    pub fn matrix(mut self, matrix: Transform2D) -> Self {
        self.matrix = matrix.concat(self.matrix);
        self
    }

    /// Rotation by `radians` (positive = clockwise on screen,
    /// y-down convention of `Transform2D::from_rotation`).
    pub fn rotation(mut self, radians: f32) -> Self {
        self.matrix = Transform2D::from_rotation(radians).concat(self.matrix);
        self
    }

    /// Uniform scale.
    pub fn scale(mut self, factor: f32) -> Self {
        self.matrix = Transform2D::from_scale(factor, factor).concat(self.matrix);
        self
    }

    /// Non-uniform scale; negative factors mirror that axis.
    pub fn scale_xy(mut self, sx: f32, sy: f32) -> Self {
        self.matrix = Transform2D::from_scale(sx, sy).concat(self.matrix);
        self
    }

    /// Translation by a logical-pixel offset (may be negative).
    pub fn translation(mut self, x: f32, y: f32) -> Self {
        self.matrix = Transform2D::from_translation(x, y).concat(self.matrix);
        self
    }

    /// Translation by a point offset.
    pub fn translation_point(mut self, offset: Point) -> Self {
        self.matrix = Transform2D::from_translation(offset.x, offset.y).concat(self.matrix);
        self
    }

    /// Skew: `x' = x + kx*y`, `y' = ky*x + y`.
    pub fn skew(mut self, kx: f32, ky: f32) -> Self {
        self.matrix = Transform2D::from_skew(kx, ky).concat(self.matrix);
        self
    }

    /// Reference point the transform rotates/scales around,
    /// resolved against the arranged layout rectangle.
    pub fn origin(mut self, origin: TransformOrigin) -> Self {
        self.origin = origin;
        self
    }

    /// The composed matrix (for tests/diagnostics).
    pub fn composed(&self) -> Transform2D {
        self.matrix
    }

    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    /// Wraps an already-built view (no widget build step).
    pub fn child_view(mut self, child: View) -> Self {
        self.child = Some(child);
        self
    }

    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.child = Some(child.build_with_context(ctx));
        self
    }

    fn wrap(self) -> View {
        let child = self.child.unwrap_or_else(|| crate::column([]));
        crate::transform_view(self.matrix, self.origin, child)
    }
}

impl Widget for Transform {
    fn build(self) -> View {
        self.wrap()
    }
}

