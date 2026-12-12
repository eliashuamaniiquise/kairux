//! Vector Graphics screen: live demos of the engine's vector
//! rasterizer (shapes, curves, transforms, gradients, clipping
//! and alpha blending) drawn through a `CustomPaint` widget.
//!
//! Sliders (real stateful widgets) drive the paint parameters:
//! rotation, scale, stroke width, opacity and curve bend are
//! read back from local state on every build, so dragging a
//! slider repaints the scene through the full
//! Layout → DisplayList → CpuBackend pipeline.

use crate::core::{Brush, Paint, PaintSink};
use crate::core::{Path, Point, Rect, Vector};
use crate::material::MaterialTheme;
use crate::widgets::{BuildContext, Column, Custom, Slider, SliderState, Text, Widget, WidgetKey};
use crate::{Color, CustomPaint, View};

use super::{GalleryApp, section};

/// Parameters of the vector scene, driven by the sliders.
struct VectorDemoPaint {
    rotation: f32,
    scale: f32,
    stroke_width: f32,
    opacity: u8,
    bend: f32,
}

impl CustomPaint for VectorDemoPaint {
    fn measure(&self) -> (usize, usize) {
        (340, 250)
    }

    fn paint(&self, canvas: &mut dyn PaintSink) {
        let panel = Paint::solid(Color(16, 26, 38));
        canvas.draw_rounded_rect(Rect::new(0.0, 0.0, 340.0, 250.0), 14.0, &panel);

        // Transform2D cell: rotated+scaled square behind the circle.
        canvas.save();
        canvas.translate(Vector::new(85.0, 72.0));
        canvas.rotate(self.rotation);
        canvas.scale(self.scale, self.scale);
        canvas.draw_rect(
            Rect::new(-30.0, -30.0, 60.0, 60.0),
            &Paint::solid(Color(42, 47, 94)).with_opacity(self.opacity),
        );
        canvas.restore();

        // Circle: vertical linear gradient in local space.
        canvas.save();
        canvas.translate(Vector::new(85.0, 72.0));
        canvas.rotate(self.rotation);
        canvas.scale(self.scale, self.scale);
        canvas.draw_circle(
            Point::new(0.0, 0.0),
            34.0,
            &Paint {
                brush: Brush::LinearGradient {
                    from: Point::new(0.0, -34.0),
                    to: Point::new(0.0, 34.0),
                    top: Color(139, 124, 246),
                    bottom: Color(255, 95, 143),
                },
                opacity: self.opacity,
                ..Paint::default()
            },
        );
        canvas.restore();

        // RoundedRect outline (top-right), rotated at half speed.
        canvas.save();
        canvas.translate(Vector::new(255.0, 72.0));
        canvas.rotate(self.rotation * 0.5);
        canvas.scale(self.scale, self.scale);
        canvas.draw_rounded_rect(
            Rect::new(-46.0, -33.0, 92.0, 66.0),
            18.0,
            &Paint::stroke(Color(15, 213, 192), self.stroke_width).with_opacity(self.opacity),
        );
        canvas.restore();

        // Path: filled + stroked triangle (bottom-left).
        canvas.save();
        canvas.translate(Vector::new(80.0, 188.0));
        canvas.scale(self.scale, self.scale);
        let mut triangle = Path::new();
        triangle.move_to(Point::new(-38.0, 28.0));
        triangle.line_to(Point::new(0.0, -32.0));
        triangle.line_to(Point::new(38.0, 28.0));
        triangle.close();
        canvas.draw_path(
            &triangle,
            &Paint::solid(Color(10, 60, 55)).with_opacity(self.opacity),
        );
        canvas.draw_path(
            &triangle,
            &Paint::stroke(Color(20, 224, 196), self.stroke_width).with_opacity(self.opacity),
        );
        canvas.restore();

        // Bézier: control polygon, curve and anchor dots.
        canvas.save();
        canvas.translate(Vector::new(190.0, 185.0));
        canvas.draw_ellipse(
            Point::new(0.0, 0.0),
            52.0,
            34.0,
            &Paint::stroke(Color(157, 127, 224), self.stroke_width * 0.7)
                .with_opacity(self.opacity),
        );
        let start = Point::new(-45.0, 25.0);
        let c1 = Point::new(-20.0, -self.bend);
        let c2 = Point::new(20.0, self.bend);
        let end = Point::new(45.0, -25.0);
        let guide = Paint::stroke(Color(120, 140, 160), 1.0);
        canvas.draw_line(start, c1, &guide);
        canvas.draw_line(end, c2, &guide);
        let mut curve = Path::new();
        curve.move_to(start);
        curve.cubic_to(c1, c2, end);
        canvas.draw_path(
            &curve,
            &Paint::stroke(Color(255, 120, 180), self.stroke_width).with_opacity(self.opacity),
        );
        for anchor in [start, c1, c2, end] {
            canvas.draw_circle(anchor, 3.0, &Paint::solid(Color(255, 255, 255)));
        }
        canvas.restore();

        // Alpha blending + clipping (bottom-right): a large
        // circle clipped to a small rect, over two translucent
        // overlapping circles.
        canvas.save();
        canvas.translate(Vector::new(282.0, 190.0));
        canvas.save();
        canvas.clip_rect(Rect::new(-42.0, -40.0, 84.0, 80.0));
        canvas.draw_circle(
            Point::new(0.0, 0.0),
            50.0,
            &Paint::solid(Color(232, 73, 15)).with_opacity(self.opacity),
        );
        canvas.restore();
        canvas.draw_circle(
            Point::new(-15.0, 0.0),
            26.0,
            &Paint::solid(Color(70, 90, 220)).with_opacity(self.opacity),
        );
        canvas.draw_circle(
            Point::new(15.0, 0.0),
            26.0,
            &Paint::solid(Color(230, 80, 90)).with_opacity(self.opacity),
        );
        canvas.restore();
    }
}

fn slider_value(ctx: &BuildContext, key: &WidgetKey, default: f32) -> f32 {
    ctx.peek_state::<SliderState>(key)
        .map(|state| state.value())
        .unwrap_or(default)
}

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let _ = app;
    let rotation_key = WidgetKey::new("gallery-vector", "rotation");
    let scale_key = WidgetKey::new("gallery-vector", "scale");
    let stroke_key = WidgetKey::new("gallery-vector", "stroke");
    let opacity_key = WidgetKey::new("gallery-vector", "opacity");
    let bend_key = WidgetKey::new("gallery-vector", "bend");

    let demo = VectorDemoPaint {
        rotation: slider_value(ctx, &rotation_key, 20.0).to_radians(),
        scale: slider_value(ctx, &scale_key, 100.0) / 100.0,
        stroke_width: slider_value(ctx, &stroke_key, 3.0),
        opacity: (slider_value(ctx, &opacity_key, 90.0) * 255.0 / 100.0) as u8,
        bend: slider_value(ctx, &bend_key, 30.0),
    };

    let slider = |key: WidgetKey,
                  id: u64,
                  label: &'static str,
                  min: f32,
                  max: f32,
                  step: f32,
                  initial: f32,
                  ctx: &mut BuildContext| {
        Slider::new(key, crate::ButtonId(id))
            .range(min, max)
            .step(step)
            .initial(initial)
            .label(Text::new(label).color(theme.colors.on_surface))
            .build(ctx)
    };

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Vector Graphics",
            "Primitivas vectoriales rasterizadas por el motor propio: de comandos DisplayList a píxeles con antialiasing por cobertura.",
            Custom::from_paint(demo).build(),
        ))
        .child(section(
            theme,
            "Controles",
            "Mueve los sliders: la escena se repinta en vivo con los mismos parámetros.",
            Column::new()
                .spacing(10)
                .stretch()
                .child(slider(rotation_key, 950, "Rotación (grados)", 0.0, 360.0, 15.0, 20.0, ctx))
                .child(slider(scale_key, 951, "Escala (%)", 50.0, 150.0, 10.0, 100.0, ctx))
                .child(slider(stroke_key, 952, "Grosor de trazo", 1.0, 12.0, 1.0, 3.0, ctx))
                .child(slider(opacity_key, 953, "Opacidad (%)", 10.0, 100.0, 10.0, 90.0, ctx))
                .child(slider(bend_key, 954, "Curvatura Bézier", -60.0, 60.0, 10.0, 30.0, ctx)),
        ))
        .child(Text::new(
            "Todo lo dibujado aquí pasa por DisplayList -> CpuBackend -> Surface (sin GPU).",
        ))
        .build()
}
