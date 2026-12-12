//! Visual paint properties and the recording sink contract.
//!
//! `Paint`/`Brush` describe *how* geometry is filled or
//! stroked, independent of widgets. Only what the CPU backend
//! actually rasterizes today is exposed as functional (solid
//! and linear-gradient brushes, fill/stroke, stroke width,
//! opacity, fill rule); future capabilities (radial gradients,
//! stroke joins/caps, patterns, filters, shaders) are named
//! here as extension points in docs only — they are NOT
//! represented as working API until implemented.
//!
//! Opacity blends over the current RGB surface with the same
//! coverage mixing the text/image paths already use; the
//! surface is deliberately not migrated to RGBA (see the phase
//! report): alpha lives in the paint, per draw.

use crate::Color;
use crate::core::color::Premultiplied;

use super::vector::{Path, Point, Rect, Vector};

/// Interpolates gradient stops in premultiplied space at
/// parameter `t` (clamped), returning a premultiplied color.
fn interpolate_stops(stops: &[GradientStop], t: f32) -> Premultiplied {
    if stops.is_empty() {
        return Premultiplied::TRANSPARENT;
    }
    let t = t.clamp(0.0, 1.0);
    let premultiply = |stop: &GradientStop| {
        Premultiplied::from_color_a(crate::core::ColorA {
            r: stop.color.0,
            g: stop.color.1,
            b: stop.color.2,
            a: stop.alpha,
        })
    };
    if t <= stops[0].position || stops.len() == 1 {
        return premultiply(&stops[0]);
    }
    if t >= stops[stops.len() - 1].position {
        return premultiply(stops.last().unwrap());
    }
    for window in stops.windows(2) {
        let (a, b) = (&window[0], &window[1]);
        if t >= a.position && t <= b.position {
            let span = b.position - a.position;
            let local = if span > 0.0 {
                (t - a.position) / span
            } else {
                0.0
            };
            let (pa, pb) = (premultiply(a), premultiply(b));
            let lerp = |x: u8, y: u8| {
                (f32::from(x) + (f32::from(y) - f32::from(x)) * local)
                    .round()
                    .clamp(0.0, 255.0) as u8
            };
            return Premultiplied::new(
                lerp(pa.r, pb.r),
                lerp(pa.g, pb.g),
                lerp(pa.b, pb.b),
                lerp(pa.a, pb.a),
            );
        }
    }
    premultiply(stops.last().unwrap())
}

/// How a path's interior is decided for filling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillRule {
    /// Non-zero winding number (the classic default).
    #[default]
    NonZero,
    /// Odd-even crossing parity (holes punch through overlaps).
    EvenOdd,
}

/// Stroke cap style at open path ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrokeCap {
    /// Flat end at the endpoint (no extension).
    #[default]
    Butt,
    /// Semicircle ending past the endpoint.
    Round,
    /// Flat end extended by half the stroke width.
    Square,
}

/// Stroke join style at interior vertices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrokeJoin {
    /// Sharp outer miter point, beveling past the miter limit.
    #[default]
    Miter,
    /// Rounded outer arc.
    Round,
    /// Straight chord across the outer corner.
    Bevel,
}

/// One stop of a multi-stop or radial gradient: `position` in
/// `0..=1` along the gradient axis (sorted ascending by the
/// `Brush` constructors), with its own alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    pub position: f32,
    pub color: Color,
    pub alpha: u8,
}

impl GradientStop {
    pub const fn new(position: f32, color: Color) -> Self {
        Self {
            position,
            color,
            alpha: 255,
        }
    }

    pub const fn with_alpha(position: f32, color: Color, alpha: u8) -> Self {
        Self {
            position,
            color,
            alpha,
        }
    }

    pub fn is_finite(self) -> bool {
        self.position.is_finite()
    }
}

/// Whether a paint fills the interior or strokes the outline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaintStyle {
    #[default]
    Fill,
    Stroke,
}

/// Color source for a paint.
#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    /// Flat color.
    Solid(Color),
    /// Linear gradient between two logical points; `t` is the
    /// projected position along `from → to`, clamped to 0..1.
    /// (Vertical gradients from the existing modifiers are the
    /// special case from=(x, top), to=(x, bottom).)
    LinearGradient {
        from: Point,
        to: Point,
        top: Color,
        bottom: Color,
    },
    /// Multi-stop linear gradient along the `from → to` axis.
    /// Stops interpolate in premultiplied space (see
    /// `Paint::sample`); use the constructor to sort/clamp them.
    LinearGradientMulti {
        from: Point,
        to: Point,
        stops: Vec<GradientStop>,
    },
    /// Radial gradient around `center`, reaching the last stop
    /// at `radius` (logical pixels; beyond it clamps).
    RadialGradient {
        center: Point,
        radius: f32,
        stops: Vec<GradientStop>,
    },
}

impl Brush {
    fn sorted_stops(mut stops: Vec<GradientStop>) -> Vec<GradientStop> {
        for stop in &mut stops {
            if !stop.position.is_finite() {
                stop.position = 0.0;
            }
            stop.position = stop.position.clamp(0.0, 1.0);
        }
        stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        stops
    }

    /// Multi-stop linear gradient (stops sorted/clamped).
    pub fn linear_multi(from: Point, to: Point, stops: Vec<GradientStop>) -> Self {
        Self::LinearGradientMulti {
            from,
            to,
            stops: Self::sorted_stops(stops),
        }
    }

    /// Radial gradient (stops sorted/clamped).
    pub fn radial(center: Point, radius: f32, stops: Vec<GradientStop>) -> Self {
        Self::RadialGradient {
            center,
            radius,
            stops: Self::sorted_stops(stops),
        }
    }
}

/// Style bundle for one draw operation.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub brush: Brush,
    pub style: PaintStyle,
    /// Stroke width in local logical pixels (ignored when
    /// filling); scaled by transform and density like geometry.
    pub stroke_width: f32,
    /// Global opacity multiplier, 0 (invisible) .. 255 (opaque).
    pub opacity: u8,
    pub fill_rule: FillRule,
    /// Open-end treatment for strokes.
    pub cap: StrokeCap,
    /// Interior-vertex treatment for strokes.
    pub join: StrokeJoin,
    /// Miter length limit (ratio over half-width; below 1 acts
    /// as 1). Ignored unless `join` is `Miter`.
    pub miter_limit: f32,
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            brush: Brush::Solid(Color(0, 0, 0)),
            style: PaintStyle::Fill,
            stroke_width: 1.0,
            opacity: 255,
            fill_rule: FillRule::NonZero,
            cap: StrokeCap::Butt,
            join: StrokeJoin::Miter,
            miter_limit: 4.0,
        }
    }
}

impl Premultiplied {
    fn to_color_a_tuple(self) -> (Color, u8) {
        let straight = self.to_color_a();
        (straight.rgb(), straight.a)
    }
}

impl Paint {
    /// Solid-fill paint.
    pub fn solid(color: Color) -> Self {
        Self {
            brush: Brush::Solid(color),
            ..Self::default()
        }
    }

    /// Solid-stroke paint with the given logical width.
    pub fn stroke(color: Color, width: f32) -> Self {
        Self {
            brush: Brush::Solid(color),
            style: PaintStyle::Stroke,
            stroke_width: width,
            ..Self::default()
        }
    }

    pub fn with_opacity(mut self, opacity: u8) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn with_fill_rule(mut self, fill_rule: FillRule) -> Self {
        self.fill_rule = fill_rule;
        self
    }

    pub fn with_cap(mut self, cap: StrokeCap) -> Self {
        self.cap = cap;
        self
    }

    pub fn with_join(mut self, join: StrokeJoin) -> Self {
        self.join = join;
        self
    }

    pub fn with_miter_limit(mut self, limit: f32) -> Self {
        self.miter_limit = limit;
        self
    }

    /// Brush color at gradient parameter `t` (clamped 0..1);
    /// solid brushes ignore `t`. Multi-stop/radial brushes
    /// interpolate premultiplied stops and return the
    /// unpremultiplied RGB (use `sample` for the alpha too).
    pub fn color_at(&self, t: f32) -> Color {
        match &self.brush {
            Brush::Solid(color) => *color,
            Brush::LinearGradient { top, bottom, .. } => {
                (*top).mix(*bottom, (t.clamp(0.0, 1.0) * 255.0) as u8)
            }
            Brush::LinearGradientMulti { stops, .. } | Brush::RadialGradient { stops, .. } => {
                interpolate_stops(stops, t).to_color_a().rgb()
            }
        }
    }

    /// Samples the brush at a logical point: `(color, alpha)`
    /// with alpha 0..255 (before paint opacity and geometric
    /// coverage, which the rasterizer applies separately —
    /// each factor exactly once).
    pub fn sample(&self, point: Point) -> (Color, u8) {
        match &self.brush {
            Brush::Solid(color) => (*color, 255),
            Brush::LinearGradient { .. } => (self.color_at(self.gradient_t(point)), 255),
            Brush::LinearGradientMulti { stops, .. } => {
                interpolate_stops(stops, self.gradient_t(point)).to_color_a_tuple()
            }
            Brush::RadialGradient {
                center,
                radius,
                stops,
            } => {
                let t = if *radius > 0.0 && radius.is_finite() {
                    point.distance_to(*center) / *radius
                } else {
                    0.0
                };
                interpolate_stops(stops, t).to_color_a_tuple()
            }
        }
    }

    /// Gradient parameter for a logical point, or 0 for solid
    /// brushes / degenerate axes.
    pub fn gradient_t(&self, point: Point) -> f32 {
        if let Brush::LinearGradient { from, to, .. }
        | Brush::LinearGradientMulti { from, to, .. } = &self.brush
        {
            let (from, to) = (*from, *to);
            let axis = to - from;
            let len2 = axis.length_squared();
            if len2 > 0.0 && len2.is_finite() {
                let rel = Vector::new(point.x - from.x, point.y - from.y);
                rel.dot(axis) / len2
            } else {
                0.0
            }
        } else {
            0.0
        }
    }

    /// True when every geometric parameter is finite and the
    /// stroke width is non-negative.
    pub fn is_finite(&self) -> bool {
        let brush_ok = match &self.brush {
            Brush::Solid(_) => true,
            Brush::LinearGradient { from, to, .. } => from.is_finite() && to.is_finite(),
            Brush::LinearGradientMulti { from, to, stops } => {
                from.is_finite()
                    && to.is_finite()
                    && !stops.is_empty()
                    && stops.iter().all(|s| s.is_finite())
            }
            Brush::RadialGradient {
                center,
                radius,
                stops,
            } => {
                center.is_finite()
                    && radius.is_finite()
                    && *radius >= 0.0
                    && !stops.is_empty()
                    && stops.iter().all(|s| s.is_finite())
            }
        };
        brush_ok
            && self.stroke_width.is_finite()
            && self.stroke_width >= 0.0
            && self.miter_limit.is_finite()
            && self.miter_limit >= 0.0
    }
}

/// Recording sink for vector drawing: the operations a
/// `CustomPaint` (or the engine `Canvas`) can emit. The engine
/// implements it over a `DisplayList`; coordinates are logical
/// pixels, transforms are the sink's current state, and
/// `save`/`restore` snapshot transform + clip depth.
pub trait PaintSink {
    fn draw_rect(&mut self, rect: Rect, paint: &Paint);
    fn draw_rounded_rect(&mut self, rect: Rect, radius: f32, paint: &Paint);
    fn draw_circle(&mut self, center: Point, radius: f32, paint: &Paint);
    fn draw_ellipse(&mut self, center: Point, rx: f32, ry: f32, paint: &Paint);
    fn draw_line(&mut self, from: Point, to: Point, paint: &Paint);
    fn draw_path(&mut self, path: &Path, paint: &Paint);
    fn save(&mut self);
    fn restore(&mut self);
    fn translate(&mut self, offset: Vector);
    fn scale(&mut self, sx: f32, sy: f32);
    /// Rotates by `radians` (positive = clockwise on screen,
    /// matching `Transform2D::from_rotation`).
    fn rotate(&mut self, radians: f32);
    fn clip_rect(&mut self, rect: Rect);
}

/// A custom-painting content: how a widget that paints its own
/// vector graphics plugs into the `View` tree. `measure`
/// returns the logical size the layout should reserve;
/// `paint` records through the sink. Implemented by user
/// widgets and by the engine's Gallery demos alike.
pub trait CustomPaint: Send + Sync {
    fn measure(&self) -> (usize, usize);
    fn paint(&self, canvas: &mut dyn PaintSink);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_defaults_and_constructors() {
        let paint = Paint::default();
        assert_eq!(paint.style, PaintStyle::Fill);
        assert_eq!(paint.opacity, 255);
        assert_eq!(paint.fill_rule, FillRule::NonZero);
        assert!(paint.is_finite());

        let stroke = Paint::stroke(Color(9, 9, 9), 2.5).with_opacity(128);
        assert_eq!(stroke.style, PaintStyle::Stroke);
        assert_eq!(stroke.opacity, 128);
        assert!(stroke.is_finite());
        assert!(!Paint::stroke(Color(0, 0, 0), -1.0).is_finite());
        assert!(!Paint::stroke(Color(0, 0, 0), f32::NAN).is_finite());
    }

    #[test]
    fn gradient_color_and_parameter() {
        let paint = Paint {
            brush: Brush::LinearGradient {
                from: Point::new(0.0, 0.0),
                to: Point::new(100.0, 0.0),
                top: Color(0, 0, 0),
                bottom: Color(255, 255, 255),
            },
            ..Paint::default()
        };
        assert_eq!(paint.color_at(0.0), Color(0, 0, 0));
        assert_eq!(paint.color_at(1.0), Color(255, 255, 255));
        assert!(paint.gradient_t(Point::new(50.0, 99.0)) > 0.49);
        assert!(paint.gradient_t(Point::new(50.0, 99.0)) < 0.51);
        // Solid brushes ignore t; degenerate axes report 0.
        assert_eq!(Paint::solid(Color(7, 8, 9)).color_at(0.5), Color(7, 8, 9));
        let degenerate = Paint {
            brush: Brush::LinearGradient {
                from: Point::new(1.0, 1.0),
                to: Point::new(1.0, 1.0),
                top: Color(0, 0, 0),
                bottom: Color(255, 255, 255),
            },
            ..Paint::default()
        };
        assert_eq!(degenerate.gradient_t(Point::new(5.0, 5.0)), 0.0);
    }
}
