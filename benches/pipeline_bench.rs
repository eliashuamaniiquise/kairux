//! Draw-pipeline benchmark (layout + composition + raster).
//!
//! Deterministic scene (no time, no randomness) exercising the
//! engine's real primitives: gradients, radii, outlines, shadows,
//! RGB image, wrapped text and clipped scroll. For each physical
//! resolution the typography cache is warmed and the median and
//! p95 of `Frame::render` are measured in release, together with
//! a pixel checksum (must match before and after the
//! DisplayList/RenderBackend refactor).
//!
//! Usage: `cargo bench --bench pipeline_bench`

use std::time::{Duration, Instant};

use kairux::widgets::{Card, Column, Container, Custom, Row, Text, VerticalScroll, Widget};
use kairux::{
    Color, CustomPaint, FontWeight, Frame, Paint, PaintSink, Point, Rect, ScrollId, View,
};

/// Imagen sintética 96x64 con degradado diagonal (determinista).
fn bench_image() -> kairux::widgets::RgbImage {
    let (width, height) = (96usize, 64usize);
    let mut pixels = vec![0u8; width * height * 3];
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) * 3;
            pixels[i] = ((x * 255) / width) as u8;
            pixels[i + 1] = ((y * 255) / height) as u8;
            pixels[i + 2] = (((x + y) * 255) / (width + height)) as u8;
        }
    }
    // RgbImage wants &'static [u8]: the bench leaks on purpose
    // (it lives as long as the process, like an embedded resource).
    let leaked: &'static [u8] = Box::leak(pixels.into_boxed_slice());
    kairux::widgets::RgbImage::new(leaked, width, height).expect("imagen válida")
}

fn scene() -> View {
    let mut rows = Vec::new();
    for i in 0..40 {
        rows.push(
            Text::new(format!("Fila de scroll {i} — texto de medición y pintado"))
                .size(15.0)
                .color(Color(210, 225, 235))
                .build(),
        );
    }
    Column::new()
        .spacing(8)
        .padding(12)
        .background(Color(24, 32, 44))
        .child(
            Text::new("Pipeline bench — layout + paint")
                .size(20.0)
                .weight(FontWeight::Bold)
                .color(Color(240, 248, 255)),
        )
        .child(
            Row::new()
                .spacing(8)
                .child(
                    Card::new()
                        .child(
                            Text::new("Tarjeta con degradado, radio y sombra")
                                .size(14.0)
                                .color(Color(230, 240, 250)),
                        )
                        .build()
                        .background(Color(40, 90, 160))
                        .gradient(Color(40, 90, 160), Color(20, 40, 90))
                        .rounded(12)
                        .elevation(4)
                        .padding(10),
                )
                .child(
                    Container::new()
                        .child(
                            Text::new("Borde y radio")
                                .size(14.0)
                                .color(Color(255, 220, 180)),
                        )
                        .build()
                        .background(Color(90, 50, 30))
                        .outline(Color(255, 180, 90))
                        .rounded(10)
                        .padding(10),
                )
                .child(bench_image().cover(180, 110)),
        )
        .child(
            VerticalScroll::new(ScrollId(7))
                .child(Column::new().spacing(6).children(rows))
                .build()
                .flex(1),
        )
        .build()
}

/// Vector scene for the Phase-02 scenarios: `count` deterministic
/// primitives painted through a `CustomPaint` (the same recording
/// path the Gallery demo uses). Positions come from a fixed formula
/// (no randomness, no time) so runs are comparable across versions.
struct PrimScene {
    count: usize,
    kind: PrimKind,
}

#[derive(Clone, Copy, PartialEq)]
enum PrimKind {
    Circles,
    Beziers,
    RotatedRects,
    ClippedCircles,
    TranslucentStrokes,
    RadialGradients,
    TransformedClips,
}

fn prim_color(i: usize) -> Color {
    match i % 4 {
        0 => Color(20, 200, 220),
        1 => Color(240, 120, 40),
        2 => Color(170, 130, 255),
        _ => Color(47, 230, 168),
    }
}

impl CustomPaint for PrimScene {
    fn measure(&self) -> (usize, usize) {
        (1280, 720)
    }

    fn paint(&self, canvas: &mut dyn PaintSink) {
        match self.kind {
            PrimKind::Circles => {
                for i in 0..self.count {
                    let x = 40.0 + ((i * 73) % 1200) as f32;
                    let y = 40.0 + ((i * 151) % 640) as f32;
                    canvas.draw_circle(
                        Point::new(x, y),
                        4.0 + (i % 5) as f32,
                        &Paint::solid(prim_color(i)),
                    );
                }
            }
            PrimKind::Beziers => {
                for i in 0..self.count {
                    let x = 60.0 + ((i * 97) % 1160) as f32;
                    let y = 60.0 + ((i * 131) % 600) as f32;
                    let bend = 30.0 + (i % 40) as f32;
                    let mut path = kairux::Path::new();
                    path.move_to(Point::new(x - 30.0, y));
                    path.cubic_to(
                        Point::new(x - 10.0, y - bend),
                        Point::new(x + 10.0, y + bend),
                        Point::new(x + 30.0, y),
                    );
                    canvas.draw_path(&path, &Paint::stroke(prim_color(i), 2.0));
                }
            }
            PrimKind::RotatedRects => {
                for i in 0..self.count {
                    let x = 60.0 + ((i * 83) % 1160) as f32;
                    let y = 60.0 + ((i * 109) % 600) as f32;
                    canvas.save();
                    canvas.translate(kairux::Vector::new(x, y));
                    canvas.rotate((i as f32) * 0.37);
                    canvas.draw_rounded_rect(
                        Rect::new(-16.0, -10.0, 32.0, 20.0),
                        5.0,
                        &Paint::solid(prim_color(i)),
                    );
                    canvas.restore();
                }
            }
            PrimKind::TranslucentStrokes => {
                // L-shaped translucent strokes: the join must
                // blend once via the union coverage mask.
                for i in 0..self.count {
                    let x = 60.0 + ((i * 89) % 1160) as f32;
                    let y = 60.0 + ((i * 137) % 600) as f32;
                    let mut path = kairux::Path::new();
                    path.move_to(Point::new(x - 30.0, y + 15.0));
                    path.line_to(Point::new(x + 20.0, y + 15.0));
                    path.line_to(Point::new(x + 20.0, y - 25.0));
                    canvas.draw_path(
                        &path,
                        &Paint::stroke(prim_color(i), 5.0)
                            .with_opacity(128)
                            .with_join(kairux::StrokeJoin::Round),
                    );
                }
            }
            PrimKind::RadialGradients => {
                for i in 0..self.count {
                    let x = 40.0 + ((i * 73) % 1200) as f32;
                    let y = 40.0 + ((i * 151) % 640) as f32;
                    canvas.draw_circle(
                        Point::new(x, y),
                        8.0 + (i % 5) as f32,
                        &Paint {
                            brush: kairux::Brush::radial(
                                Point::new(x, y),
                                8.0 + (i % 5) as f32,
                                vec![
                                    kairux::GradientStop::new(0.0, Color(255, 255, 255)),
                                    kairux::GradientStop::new(1.0, prim_color(i)),
                                ],
                            ),
                            ..Paint::default()
                        },
                    );
                }
            }
            PrimKind::TransformedClips => {
                // One rotated clip region, many circles inside it:
                // per-pixel rotated tests only over the mask.
                canvas.save();
                canvas.translate(kairux::Vector::new(640.0, 360.0));
                canvas.rotate(0.6);
                canvas.clip_rect(Rect::new(-300.0, -200.0, 600.0, 400.0));
                for i in 0..self.count {
                    let x = -580.0 + ((i * 73) % 1160) as f32;
                    let y = -320.0 + ((i * 151) % 640) as f32;
                    canvas.draw_circle(Point::new(x, y), 6.0, &Paint::solid(prim_color(i)));
                }
                canvas.restore();
            }
            PrimKind::ClippedCircles => {
                canvas.save();
                canvas.clip_rect(Rect::new(440.0, 220.0, 400.0, 280.0));
                for i in 0..self.count {
                    let x = 40.0 + ((i * 73) % 1200) as f32;
                    let y = 40.0 + ((i * 151) % 640) as f32;
                    canvas.draw_circle(Point::new(x, y), 6.0, &Paint::solid(prim_color(i)));
                }
                canvas.restore();
            }
        }
    }
}

/// Times one vector scenario at 1280x720 (warmup + median of 15).
fn bench_vector(name: &str, scene: PrimScene) {
    let view = Custom::from_paint(scene).build();
    let mut frame = Frame::new(1280, 720, Color(10, 16, 24)).expect("frame");
    for _ in 0..3 {
        frame.render(&view).expect("warmup");
    }
    let mut totals = Vec::new();
    let (mut layouts, mut composes, mut rasters) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..15 {
        let start = Instant::now();
        frame.render(&view).expect("render");
        totals.push(start.elapsed());
        let stats = frame.frame_stats();
        layouts.push(stats.layout_duration);
        composes.push(stats.composition_duration);
        rasters.push(stats.raster_duration);
    }
    let (median, p95) = median_p95(totals);
    let (lm, _) = median_p95(layouts);
    let (cm, _) = median_p95(composes);
    let (rm, _) = median_p95(rasters);
    let last = frame.frame_stats();
    println!(
        "vector {name}: mediana={:.3} ms p95={:.3} ms (layout={:.3} composición={:.3} raster={:.3}) comandos={} checksum={}",
        median.as_secs_f64() * 1e3,
        p95.as_secs_f64() * 1e3,
        lm.as_secs_f64() * 1e3,
        cm.as_secs_f64() * 1e3,
        rm.as_secs_f64() * 1e3,
        last.draw_commands,
        checksum(&frame),
    );
}

fn checksum(frame: &Frame) -> u64 {
    let mut sum = 0u64;
    for &Color(r, g, b) in frame.pixels() {
        sum = sum
            .wrapping_add(u64::from(r) * 3)
            .wrapping_add(u64::from(g) * 5)
            .wrapping_add(u64::from(b) * 7);
    }
    sum
}

fn median_p95(mut samples: Vec<Duration>) -> (Duration, Duration) {
    samples.sort();
    let n = samples.len();
    let median = samples[n / 2];
    let p95 = samples[((n as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(n - 1)];
    (median, p95)
}

fn main() {
    let view = scene();
    for (width, height) in [(640, 420), (1280, 720), (1920, 1080), (2560, 1440)] {
        let mut frame = Frame::new(width, height, Color(24, 32, 44)).expect("frame");
        // First render (cold typography cache) + warmup.
        let cold_start = Instant::now();
        frame.render(&view).expect("render frío");
        let cold = cold_start.elapsed();
        for _ in 0..5 {
            frame.render(&view).expect("render de calentamiento");
        }
        let mut samples = Vec::new();
        for _ in 0..30 {
            let start = Instant::now();
            frame.render(&view).expect("render medido");
            samples.push(start.elapsed());
        }
        let (median, p95) = median_p95(samples);
        println!(
            "{width}x{height}: frío={:.3} ms  mediana={:.3} ms  p95={:.3} ms  checksum={}  píxeles={}",
            cold.as_secs_f64() * 1e3,
            median.as_secs_f64() * 1e3,
            p95.as_secs_f64() * 1e3,
            checksum(&frame),
            frame.pixels().len(),
        );
        // Per-phase breakdown (DisplayList pipeline only):
        // medians of layout/composition/raster.
        let (mut layouts, mut composes, mut rasters) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..10 {
            frame.render(&view).expect("render por fases");
            let stats = frame.frame_stats();
            layouts.push(stats.layout_duration);
            composes.push(stats.composition_duration);
            rasters.push(stats.raster_duration);
        }
        let last = frame.frame_stats();
        let (lm, _) = median_p95(layouts);
        let (cm, _) = median_p95(composes);
        let (rm, _) = median_p95(rasters);
        println!(
            "  fases: layout={:.3} ms  composición={:.3} ms  raster={:.3} ms  comandos={}  lista={} B",
            lm.as_secs_f64() * 1e3,
            cm.as_secs_f64() * 1e3,
            rm.as_secs_f64() * 1e3,
            last.draw_commands,
            last.display_list_bytes,
        );
    }

    // Phase-02 vector scenarios at a fixed 1280x720 (the pipeline
    // resolutions above are the regression baseline; these add
    // primitive-count scaling on top of the same engine).
    bench_vector(
        "circulos-100",
        PrimScene {
            count: 100,
            kind: PrimKind::Circles,
        },
    );
    bench_vector(
        "circulos-1000",
        PrimScene {
            count: 1000,
            kind: PrimKind::Circles,
        },
    );
    bench_vector(
        "circulos-10000",
        PrimScene {
            count: 10000,
            kind: PrimKind::Circles,
        },
    );
    bench_vector(
        "bezier-1000",
        PrimScene {
            count: 1000,
            kind: PrimKind::Beziers,
        },
    );
    bench_vector(
        "rotados-1000",
        PrimScene {
            count: 1000,
            kind: PrimKind::RotatedRects,
        },
    );
    bench_vector(
        "clipping-1000",
        PrimScene {
            count: 1000,
            kind: PrimKind::ClippedCircles,
        },
    );
    bench_vector(
        "translucent-strokes-1000",
        PrimScene {
            count: 1000,
            kind: PrimKind::TranslucentStrokes,
        },
    );
    bench_vector(
        "radial-gradients-1000",
        PrimScene {
            count: 1000,
            kind: PrimKind::RadialGradients,
        },
    );
    bench_vector(
        "transformed-clips-1000",
        PrimScene {
            count: 1000,
            kind: PrimKind::TransformedClips,
        },
    );
}
