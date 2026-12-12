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
//! transform with a solid or vertical-gradient brush record
//! `FillRoundedRect` (the painter's optimized path), never the
//! general vector rasterizer. Anything else (rotated/scaled
//! geometry, strokes, circles, arbitrary paths) records a
//! `DrawPath`.

use crate::Color;
use crate::core::{Brush, Paint, PaintSink, PaintStyle};
use crate::core::{Path, Point, Rect, Transform2D, Vector};

use super::commands::DrawCommand;
use super::display_list::DisplayList;
use super::painter::RoundedRect;
use super::surface::Clip;

/// Records drawing commands into a list under a mutable
/// transform/clip state.
pub(super) struct Canvas<'list, 'cmd> {
    list: &'list mut DisplayList<'cmd>,
    transform: Transform2D,
    clip_depth: usize,
    saved: Vec<(Transform2D, usize)>,
}

impl<'list, 'cmd> Canvas<'list, 'cmd> {
    pub(super) fn new(list: &'list mut DisplayList<'cmd>) -> Self {
        Self {
            list,
            transform: Transform2D::IDENTITY,
            clip_depth: 0,
            saved: Vec::new(),
        }
    }

    /// Canvas whose local origin sits at `(dx, dy)` logical
    /// pixels (used for custom content inside a padded view).
    pub(super) fn with_origin(list: &'list mut DisplayList<'cmd>, dx: f32, dy: f32) -> Self {
        Self {
            transform: Transform2D::from_translation(dx, dy),
            ..Self::new(list)
        }
    }

    fn emit_path(&mut self, path: Path, paint: &Paint) {
        self.list.push(DrawCommand::DrawPath {
            path,
            transform: self.transform,
            paint: *paint,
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

    fn fill_fast_path(&mut self, rect: Rect, radius: f32, paint: &Paint) -> bool {
        if !self.transform.is_identity() || paint.style != PaintStyle::Fill {
            return false;
        }
        let Some((top, bottom)) = Self::vertical_gradient(paint, rect) else {
            return false;
        };
        let Some(mut rounded) = Self::integral_rect(rect) else {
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

impl PaintSink for Canvas<'_, '_> {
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
        let mut path = Path::new();
        path.move_to(from);
        path.line_to(to);
        self.emit_path(path, paint);
    }

    fn draw_path(&mut self, path: &Path, paint: &Paint) {
        self.list.push(DrawCommand::DrawPath {
            path: path.clone(),
            transform: self.transform,
            paint: *paint,
        });
    }

    fn save(&mut self) {
        self.saved.push((self.transform, self.clip_depth));
    }

    fn restore(&mut self) {
        let Some((transform, clip_depth)) = self.saved.pop() else {
            return;
        };
        while self.clip_depth > clip_depth {
            self.list.push(DrawCommand::PopClip);
            self.clip_depth -= 1;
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
        // Backend clips are axis-aligned logical rects: a
        // rotated clip becomes its (conservative) bounds.
        let bounds = self.transform.map_rect(rect);
        let clip = Clip {
            left: bounds.x.floor().max(0.0) as usize,
            top: bounds.y.floor().max(0.0) as usize,
            right: bounds.right().ceil().max(0.0) as usize,
            bottom: bounds.bottom().ceil().max(0.0) as usize,
        };
        self.list.push(DrawCommand::PushClip(clip));
        self.clip_depth += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::commands::DrawCommand;

    fn canvas_with<'l, 'c>(list: &'l mut DisplayList<'c>) -> Canvas<'l, 'c> {
        Canvas::new(list)
    }

    #[test]
    fn identity_solid_rect_uses_fast_fill_path() {
        let mut list = DisplayList::new();
        canvas_with(&mut list).draw_rect(
            Rect::new(2.0, 3.0, 10.0, 20.0),
            &Paint::solid(Color(255, 0, 0)),
        );
        // (el Canvas temporal se suelta al final de la sentencia)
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
