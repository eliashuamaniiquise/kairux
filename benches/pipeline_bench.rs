//! Benchmark del pipeline de dibujo (layout + composición + raster).
//!
//! Escena determinista (sin tiempo ni aleatoriedad) que ejercita las
//! primitivas reales del motor: degradados, radios, bordes, sombras,
//! imagen RGB, texto con wrap y scroll con clipping. Para cada
//! resolución física se calienta la caché tipográfica y se mide la
//! mediana y el p95 de `Frame::render` en release, junto con un
//! checksum de píxeles (debe coincidir entre el pipeline anterior y
//! el posterior a la refactorización DisplayList/RenderBackend).
//!
//! Uso: `cargo bench --bench pipeline_bench`

use std::time::{Duration, Instant};

use kairux::widgets::{Card, Column, Container, Row, Text, VerticalScroll};
use kairux::{Color, FontWeight, Frame, ScrollId, View};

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
    // RgbImage pide &'static [u8]: el bench filtra la fuga a propósito
    // (vive lo que dura el proceso, igual que un recurso embebido).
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
        // Primer render (caché tipográfica fría) + calentamiento.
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
        // Desglose por fases del pipeline (solo pipeline con
        // DisplayList): medianas de layout/composición/raster.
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
}
