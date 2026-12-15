//! Recording canvas: the user-facing drawing API that emits
//! `DrawCommand`s into a `DisplayList` without ever touching
//! the surface.
//!
//! State is (transform, clip depth): `translate`/`scale`/
//! `rotate` compose into the current transform (local-space
//! semantics, like Skia: new ops apply to points first, then
//! the accumulated transform), `clip_rect` emits a PushClip of
//! the transformed rect's bounds, and `save`/`restore`
//! snapshot/roll back both (restore emits the PopClips needed
//! to return to the saved clip depth). Vector operations
//! record one `DrawPath` with the transform baked as its
//! local-to-device mapping.
//!
//! Fast paths preserve the existing optimized primitives:
//! axis-aligned filled rects/rounded rects under the identity
//! transform — or under a pure translation landing on integral
//! logical coordinates (R06.2, baked into the emitted rect) —
//! with a solid or vertical-gradient brush record
//! `FillRoundedRect` (the painter's optimized path), never the
//! general vector rasterizer. Anything else (rotated/scaled
//! geometry, strokes, circles, arbitrary paths) records a
//! `DrawPath`.

use crate::Color;
use crate::core::{
    BlendMode, Brush, LayerOptions, OpacityMask, Paint, PaintSink, PaintStyle, StrokeCap,
};
use crate::core::{Path, Point, Rect, Transform2D, Vector};

use super::commands::DrawCommand;
use super::display_list::DisplayList;
use super::painter::RoundedRect;
use super::surface::Clip;

/// Records drawing commands into a list under a mutable
/// transform/clip state.
/// Which kind of clip the canvas emitted (for restore balancing).
#[derive(Clone, Copy, PartialEq)]
enum CanvasClip {
    Axis,
    Transformed,
}

pub(super) struct Canvas<'list> {
    list: &'list mut DisplayList,
    transform: Transform2D,
    local_bounds: Rect,
    clips: Vec<CanvasClip>,
    /// Clip depth recorded at each open layer (restore_layer
    /// truncates silently: the backend truncates too).
    layers: Vec<usize>,
    masks: usize,
    saved: Vec<(Transform2D, usize, usize, usize)>,
}

impl<'list> Canvas<'list> {
    pub(super) fn new(list: &'list mut DisplayList) -> Self {
        Self {
            list,
            transform: Transform2D::IDENTITY,
            local_bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
            clips: Vec::new(),
            layers: Vec::new(),
            masks: 0,
            saved: Vec::new(),
        }
    }

    /// Canvas whose local origin sits at `(dx, dy)` logical
    /// pixels (used for custom content inside a padded view).
    pub(super) fn with_origin(list: &'list mut DisplayList, dx: f32, dy: f32) -> Self {
        Self {
            transform: Transform2D::from_translation(dx, dy),
            ..Self::new(list)
        }
    }

    /// Pre-multiplies an outer (ancestor) transform: device =
    /// `outer ∘ canvas ∘ local` from here on (M06.2 subtree
    /// transforms applied around custom paint).
    pub(super) fn premultiply_global(&mut self, outer: Transform2D) {
        self.transform = outer.concat(self.transform);
    }

    /// Sets the authoritative resolved local bounds handed to
    /// the painter via `PaintSink::local_bounds` (LAY-15).
    pub(super) fn set_local_bounds(&mut self, bounds: Rect) {
        self.local_bounds = bounds;
    }

    fn emit_path(&mut self, path: Path, paint: &Paint) {
        self.list.push(DrawCommand::DrawPath {
            path,
            transform: self.transform,
            paint: paint.clone(),
        });
    }

    /// Backend gradient pair when this paint can use the
    /// optimized vertical fill exactly (identity transform is
    /// checked by callers). Returns None for arbitrary axes.
    fn vertical_gradient(paint: &Paint, rect: Rect) -> Option<(Color, Color)> {
        match paint.brush {
            Brush::Solid(color) => Some((color, color)),
            Brush::LinearGradient {
                from,
                to,
                top,
                bottom,
            } => {
                let vertical = from.x == to.x && from.y == rect.y && to.y == rect.y + rect.height;
                vertical.then_some((top, bottom))
            }
            // Multi-stop/radial always take the vector path.
            Brush::LinearGradientMulti { .. } | Brush::RadialGradient { .. } => None,
        }
    }

    /// Integer logical rect for the fast path, if every field
    /// is integral (fractional geometry goes through DrawPath).
    fn integral_rect(rect: Rect) -> Option<RoundedRect> {
        let integral = |v: f32| v.fract() == 0.0 && v.is_finite();
        if integral(rect.x) && integral(rect.y) && integral(rect.width) && integral(rect.height) {
            Some(RoundedRect {
                x: rect.x as i128,
                y: rect.y as i128,
                width: rect.width as usize,
                height: rect.height as usize,
                radius: 0,
            })
        } else {
            None
        }
    }

    /// Maps every point of a gradient brush through `transform`
    /// (mask gradients are sampled in device logical space).
    fn transform_gradient(paint: &Paint, transform: Transform2D) -> Paint {
        let map = |point: Point| transform.map_point(point);
        let brush = match &paint.brush {
            Brush::Solid(_) => paint.brush.clone(),
            Brush::LinearGradient {
                from,
                to,
                top,
                bottom,
            } => Brush::LinearGradient {
                from: map(*from),
                to: map(*to),
                top: *top,
                bottom: *bottom,
            },
            Brush::LinearGradientMulti { from, to, stops } => Brush::LinearGradientMulti {
                from: map(*from),
                to: map(*to),
                stops: stops.clone(),
            },
            Brush::RadialGradient {
                center,
                radius,
                stops,
            } => Brush::RadialGradient {
                center: map(*center),
                radius: *radius,
                stops: stops.clone(),
            },
        };
        Paint {
            brush,
            ..paint.clone()
        }
    }

    fn rotated_depth(&self) -> usize {
        self.clips
            .iter()
            .filter(|kind| **kind == CanvasClip::Transformed)
            .count()
    }

    fn fill_fast_path(&mut self, rect: Rect, radius: f32, paint: &Paint) -> bool {
        // The optimized fill only understands axis clips: under a
        // rotated clip everything must go through DrawPath, whose
        // mask composite tests the exact rotated region.
        if paint.style != PaintStyle::Fill
            || paint.blend_mode != BlendMode::SourceOver
            || self.rotated_depth() > 0
        {
            return false;
        }
        // R06.2: a pure accumulated translation may enter the fast
        // path by baking it into the emitted rect. The command
        // then describes exactly the device-space rect the
        // identity path would emit at the translated position,
        // so spans and antialiasing are identical by
        // construction. Scale, rotation, skew, and translations
        // landing on fractional logical coordinates keep the
        // general path (no permissive rounding).
        let (tx, ty) = if self.transform.is_identity() {
            (0.0, 0.0)
        } else if self.transform.a == 1.0
            && self.transform.d == 1.0
            && self.transform.b == 0.0
            && self.transform.c == 0.0
            && self.transform.e.is_finite()
            && self.transform.f.is_finite()
        {
            (self.transform.e, self.transform.f)
        } else {
            return false;
        };
        let Some((top, bottom)) = Self::vertical_gradient(paint, rect) else {
            return false;
        };
        let device_rect = Rect::new(rect.x + tx, rect.y + ty, rect.width, rect.height);
        let Some(mut rounded) = Self::integral_rect(device_rect) else {
            return false;
        };
        if radius.fract() != 0.0 || !radius.is_finite() {
            return false;
        }
        rounded.radius = (radius as usize)
            .min(rounded.width / 2)
            .min(rounded.height / 2);
        // Opacity < 255 cannot use the opaque fill path's direct
        // writes: the painter blends only in its AA edges, so
        // translucent fills go through the vector rasterizer
        // (which blends per pixel) to stay correct.
        if paint.opacity != 255 {
            return false;
        }
        self.list.push(DrawCommand::FillRoundedRect {
            rect: rounded,
            top,
            bottom,
        });
        true
    }
}

impl PaintSink for Canvas<'_> {
    fn local_bounds(&self) -> Rect {
        self.local_bounds
    }

    fn draw_rect(&mut self, rect: Rect, paint: &Paint) {
        if self.fill_fast_path(rect, 0.0, paint) {
            return;
        }
        let mut path = Path::new();
        path.add_rect(rect);
        self.emit_path(path, paint);
    }

    fn draw_rounded_rect(&mut self, rect: Rect, radius: f32, paint: &Paint) {
        if self.fill_fast_path(rect, radius, paint) {
            return;
        }
        let mut path = Path::new();
        path.add_rounded_rect(rect, radius);
        self.emit_path(path, paint);
    }

    fn draw_circle(&mut self, center: Point, radius: f32, paint: &Paint) {
        let mut path = Path::new();
        path.add_circle(center, radius);
        self.emit_path(path, paint);
    }

    fn draw_ellipse(&mut self, center: Point, rx: f32, ry: f32, paint: &Paint) {
        let mut path = Path::new();
        path.add_ellipse(center, rx, ry);
        self.emit_path(path, paint);
    }

    fn draw_line(&mut self, from: Point, to: Point, paint: &Paint) {
        // KPA-II.5B: an axis-aligned straight stroke with butt
        // or square caps outlines exactly a rectangle (the
        // segment expanded by width/2 perpendicularly, plus
        // width/2 longitudinally for square caps). Routing it
        // through the filled-rectangle path is pixel-identical
        // to the stroked polygon — span fill when integral,
        // the same analytic polygon coverage otherwise — and
        // keeps R06.2 translation behavior. Round caps,
        // diagonals, zero-length and degenerate widths keep
        // the general stroke path.
        if paint.style == PaintStyle::Stroke
            && matches!(paint.cap, StrokeCap::Butt | StrokeCap::Square)
            && paint.stroke_width.is_finite()
            && paint.stroke_width > 0.0
            && from != to
        {
            let half = paint.stroke_width / 2.0;
            let extend = if paint.cap == StrokeCap::Square {
                half
            } else {
                0.0
            };
            let rect = if from.y == to.y {
                Rect::new(
                    from.x.min(to.x) - extend,
                    from.y - half,
                    (to.x - from.x).abs() + 2.0 * extend,
                    paint.stroke_width,
                )
            } else if from.x == to.x {
                Rect::new(
                    from.x - half,
                    from.y.min(to.y) - extend,
                    paint.stroke_width,
                    (to.y - from.y).abs() + 2.0 * extend,
                )
            } else {
                Rect::new(0.0, 0.0, 0.0, 0.0)
            };
            if rect.width > 0.0 && rect.height > 0.0 {
                let mut fill = paint.clone();
                fill.style = PaintStyle::Fill;
                if self.fill_fast_path(rect, 0.0, &fill) {
                    return;
                }
                let mut path = Path::new();
                path.add_rect(rect);
                self.emit_path(path, &fill);
                return;
            }
        }
        let mut path = Path::new();
        path.move_to(from);
        path.line_to(to);
        self.emit_path(path, paint);
    }

    fn draw_text(
        &mut self,
        text: &str,
        at: Point,
        style: &crate::typography::TextStyle,
        family: &crate::typography::FontFamily,
        color: Color,
    ) {
        if text.is_empty() {
            return;
        }
        // Exact transformed text (M06.2): the run is emitted in
        // canvas-local coordinates with the full canvas
        // transform; executors map glyph geometry by it
        // (rotation included), replacing the former
        // position-map + font-scale approximation.
        self.list.push(DrawCommand::DrawText {
            x: at.x.round() as i128,
            y: at.y.round() as i128,
            value: text.to_string(),
            color,
            family: family.clone(),
            style: *style,
            wrap: crate::typography::TextWrap::None,
            align: crate::typography::TextAlign::Start,
            max_width: None,
            transform: self.transform,
        });
    }

    fn draw_path(&mut self, path: &Path, paint: &Paint) {
        self.list.push(DrawCommand::DrawPath {
            path: path.clone(),
            transform: self.transform,
            paint: paint.clone(),
        });
    }

    fn save(&mut self) {
        self.saved.push((
            self.transform,
            self.clips.len(),
            self.layers.len(),
            self.masks,
        ));
    }

    fn restore(&mut self) {
        let Some((transform, clip_len, layer_len, mask_len)) = self.saved.pop() else {
            return;
        };
        // Layers close first (the backend truncates the clips
        // opened inside them along with the layer), then the
        // remaining clips, then masks.
        while self.layers.len() > layer_len {
            self.restore_layer();
        }
        while self.clips.len() > clip_len {
            self.list.push(DrawCommand::PopClip);
            self.clips.pop();
        }
        while self.masks > mask_len {
            self.list.push(DrawCommand::PopOpacityMask);
            self.masks -= 1;
        }
        self.transform = transform;
    }

    fn translate(&mut self, offset: Vector) {
        self.transform = self
            .transform
            .concat(Transform2D::from_translation(offset.x, offset.y));
    }

    fn scale(&mut self, sx: f32, sy: f32) {
        self.transform = self.transform.concat(Transform2D::from_scale(sx, sy));
    }

    fn rotate(&mut self, radians: f32) {
        self.transform = self.transform.concat(Transform2D::from_rotation(radians));
    }

    fn clip_rect(&mut self, rect: Rect) {
        let t = self.transform;
        let axis_aligned = t.b == 0.0 && t.c == 0.0 && t.a > 0.0 && t.d > 0.0;
        if axis_aligned {
            // Exact axis clip: the transformed rect is a rect.
            let bounds = t.map_rect(rect);
            self.list.push(DrawCommand::PushClip(Clip {
                left: bounds.x.floor().max(0.0) as usize,
                top: bounds.y.floor().max(0.0) as usize,
                right: bounds.right().ceil().max(0.0) as usize,
                bottom: bounds.bottom().ceil().max(0.0) as usize,
            }));
            self.clips.push(CanvasClip::Axis);
        } else if t.inverse().is_some() {
            // Rotated/sheared clip: exact per-pixel test in the
            // backend against this local rect (not its bounds).
            self.list
                .push(DrawCommand::PushTransformedClip { rect, transform: t });
            self.clips.push(CanvasClip::Transformed);
        } else {
            // Singular transform: nothing can be visible.
            self.list.push(DrawCommand::PushClip(Clip {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            }));
            self.clips.push(CanvasClip::Axis);
        }
    }

    fn save_layer(&mut self, options: &LayerOptions) {
        self.list.push(DrawCommand::BeginLayer {
            options: *options,
            bounds: None,
        });
        self.layers.push(self.clips.len());
    }

    fn save_layer_with_bounds(&mut self, bounds: Rect, options: &LayerOptions) {
        let device_bounds = self.transform.map_rect(bounds);
        self.list.push(DrawCommand::BeginLayer {
            options: *options,
            bounds: Some(device_bounds),
        });
        self.layers.push(self.clips.len());
    }

    fn restore_layer(&mut self) {
        let Some(clip_len) = self.layers.pop() else {
            return;
        };
        self.list.push(DrawCommand::EndLayer);
        // Silent: EndLayer makes the backend truncate its clip
        // stack to the same depth, so no PopClip is emitted.
        self.clips.truncate(clip_len);
    }

    fn push_opacity_mask(&mut self, mask: &OpacityMask) {
        let recorded = match mask {
            OpacityMask::Gradient(paint) => {
                OpacityMask::Gradient(Self::transform_gradient(paint, self.transform))
            }
            OpacityMask::Path(path, transform) => {
                OpacityMask::Path(path.clone(), self.transform.concat(*transform))
            }
        };
        self.list.push(DrawCommand::PushOpacityMask(recorded));
        self.masks += 1;
    }

    fn pop_opacity_mask(&mut self) {
        if self.masks > 0 {
            self.list.push(DrawCommand::PopOpacityMask);
            self.masks -= 1;
        }
    }

    fn draw_backdrop_blur(&mut self, rect: Rect, sigma: f32, opacity: u8) {
        self.list.push(DrawCommand::DrawBackdropBlur {
            rect: self.transform.map_rect(rect),
            sigma,
            opacity,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::commands::DrawCommand;

    fn canvas_with<'l>(list: &'l mut DisplayList) -> Canvas<'l> {
        Canvas::new(list)
    }

    #[test]
    fn identity_solid_rect_uses_fast_fill_path() {
        let mut list = DisplayList::new();
        canvas_with(&mut list).draw_rect(
            Rect::new(2.0, 3.0, 10.0, 20.0),
            &Paint::solid(Color(255, 0, 0)),
        );
        // (the temporary Canvas is dropped at the end of the statement)
        assert_eq!(list.len(), 1);
        match &list.commands()[0] {
            DrawCommand::FillRoundedRect { rect, top, bottom } => {
                assert_eq!((rect.x, rect.y, rect.width, rect.height), (2, 3, 10, 20));
                assert_eq!(*top, Color(255, 0, 0));
                assert_eq!(*bottom, Color(255, 0, 0));
            }
            other => panic!("expected fast fill, got {other:?}"),
        }
    }

    #[test]
    fn transformed_or_translucent_rect_goes_through_draw_path() {
        let mut list = DisplayList::new();
        let mut canvas = canvas_with(&mut list);
        canvas.rotate(0.5);
        canvas.draw_rect(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            &Paint::solid(Color(255, 0, 0)),
        );
        assert!(matches!(list.commands()[0], DrawCommand::DrawPath { .. }));

        let mut list2 = DisplayList::new();
        canvas_with(&mut list2).draw_rect(
            Rect::new(0.0, 0.0, 10.0, 10.0),
            &Paint::solid(Color(255, 0, 0)).with_opacity(128),
        );
        assert!(matches!(list2.commands()[0], DrawCommand::DrawPath { .. }));
    }

    #[test]
    fn save_restore_rebalances_clips_and_transform() {
        let mut list = DisplayList::new();
        {
            let mut canvas = canvas_with(&mut list);
            canvas.save();
            canvas.translate(Vector::new(5.0, 0.0));
            canvas.clip_rect(Rect::new(0.0, 0.0, 10.0, 10.0));
            canvas.clip_rect(Rect::new(0.0, 0.0, 4.0, 4.0));
            canvas.restore();
            // After restore the transform is identity again:
            // the next rect takes the fast path.
            canvas.draw_rect(Rect::new(0.0, 0.0, 3.0, 3.0), &Paint::solid(Color(1, 1, 1)));
        }
        let pushes = list
            .commands()
            .iter()
            .filter(|c| matches!(c, DrawCommand::PushClip(_)))
            .count();
        let pops = list
            .commands()
            .iter()
            .filter(|c| matches!(c, DrawCommand::PopClip))
            .count();
        assert_eq!(
            pushes, pops,
            "restore debe cerrar los clips abiertos tras save"
        );
        assert!(matches!(
            list.commands().last(),
            Some(DrawCommand::FillRoundedRect { .. })
        ));
    }

    #[test]
    fn rotated_clip_emits_transformed_clip_and_restores() {
        let mut list = DisplayList::new();
        {
            let mut canvas = canvas_with(&mut list);
            canvas.save();
            canvas.rotate(0.7);
            canvas.clip_rect(Rect::new(-10.0, -10.0, 20.0, 20.0));
            canvas.restore();
        }
        let transformed = list
            .commands()
            .iter()
            .filter(|c| matches!(c, DrawCommand::PushTransformedClip { .. }))
            .count();
        let pops = list
            .commands()
            .iter()
            .filter(|c| matches!(c, DrawCommand::PopClip))
            .count();
        assert_eq!(transformed, 1);
        assert_eq!(pops, 1, "restore debe cerrar el clip transformado");
    }

    #[test]
    fn layers_masks_and_backdrop_record_balanced_commands() {
        let mut list = DisplayList::new();
        {
            let mut canvas = canvas_with(&mut list);
            canvas.save();
            canvas.push_opacity_mask(&OpacityMask::linear_gradient(
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                vec![crate::core::GradientStop::new(0.0, Color(255, 255, 255))],
            ));
            canvas.save_layer_with_bounds(
                Rect::new(0.0, 0.0, 10.0, 10.0),
                &LayerOptions::default().with_opacity(128),
            );
            canvas.clip_rect(Rect::new(0.0, 0.0, 5.0, 5.0));
            // restore() must close the layer (EndLayer) and the
            // mask (PopOpacityMask), discarding the inner clip
            // silently with the layer.
            canvas.restore();
            canvas.draw_backdrop_blur(Rect::new(0.0, 0.0, 4.0, 4.0), 2.0, 255);
        }
        let count = |pred: &dyn Fn(&DrawCommand) -> bool| {
            list.commands().iter().filter(|c| pred(c)).count()
        };
        assert_eq!(count(&|c| matches!(c, DrawCommand::BeginLayer { .. })), 1);
        assert_eq!(count(&|c| matches!(c, DrawCommand::EndLayer)), 1);
        assert_eq!(count(&|c| matches!(c, DrawCommand::PushOpacityMask(_))), 1);
        assert_eq!(count(&|c| matches!(c, DrawCommand::PopOpacityMask)), 1);
        assert_eq!(
            count(&|c| matches!(c, DrawCommand::DrawBackdropBlur { .. })),
            1
        );
        // The clip inside the layer needs no PopClip: EndLayer
        // truncates backend-side.
        assert_eq!(count(&|c| matches!(c, DrawCommand::PopClip)), 0);
    }

    #[test]
    fn circle_and_line_record_draw_path() {
        let mut list = DisplayList::new();
        let mut canvas = canvas_with(&mut list);
        canvas.draw_circle(Point::new(5.0, 5.0), 3.0, &Paint::solid(Color(9, 9, 9)));
        canvas.draw_line(
            Point::new(0.0, 0.0),
            Point::new(9.0, 9.0),
            &Paint::stroke(Color(9, 9, 9), 1.5),
        );
        assert_eq!(list.len(), 2);
        assert!(
            list.commands()
                .iter()
                .all(|c| matches!(c, DrawCommand::DrawPath { .. }))
        );
    }
}
