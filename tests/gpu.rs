//! Phase 05A GPU backend integration.
//!
//! Without the `vulkan` feature, a GPU preference must fail
//! cleanly (Unsupported) — never silently fall back. With
//! it, the test renders a small scene offscreen on real
//! Vulkan hardware when available and compares against the
//! CPU backend with explicit tolerances (SDF analytic AA vs
//! painter coverage differ legitimately at edges): mean
//! error per channel < 2, under 2% of samples beyond 8.
//! On machines without a Vulkan loader/device, creation
//! error is the documented outcome and the test passes.

use kairux::widgets::{Column, Custom, Text, Widget};
use kairux::{
    BackendPreference, BlendMode, Brush, Color, CustomPaint, Frame, Paint, PaintSink, Path, Point,
    Rect,
};

struct Scene;
impl CustomPaint for Scene {
    fn measure(&self) -> (usize, usize) {
        (200, 120)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        canvas.draw_rect(
            Rect::new(0.0, 0.0, 200.0, 120.0),
            &Paint {
                brush: Brush::LinearGradient {
                    from: Point::new(0.0, 0.0),
                    to: Point::new(0.0, 120.0),
                    top: Color(255, 0, 0),
                    bottom: Color(0, 0, 255),
                },
                ..Paint::default()
            },
        );
        canvas.draw_rounded_rect(
            Rect::new(60.0, 35.0, 80.0, 50.0),
            10.0,
            &Paint::solid(Color(0, 220, 0)),
        );
        canvas.draw_rect(
            Rect::new(8.0, 8.0, 16.0, 16.0),
            &Paint::solid(Color(255, 255, 255)),
        );
    }
}

#[test]
fn gpu_preference_without_vulkan_feature_errors() {
    #[cfg(not(feature = "vulkan"))]
    {
        let result =
            Frame::with_backend_preference(200, 120, Color(10, 10, 10), BackendPreference::Gpu);
        assert!(
            result.is_err(),
            "Gpu without the feature must fail explicitly"
        );
    }
    #[cfg(feature = "vulkan")]
    {
        // Covered by the offscreen test below.
    }
}

#[test]
fn cpu_preference_and_auto_stay_on_cpu() {
    let view = Custom::from_paint(Scene).build();
    for preference in [BackendPreference::Cpu, BackendPreference::Auto] {
        let mut frame = Frame::with_backend_preference(200, 120, Color(10, 10, 10), preference)
            .expect("CPU/Auto frame");
        assert_eq!(frame.gpu_info().device_name, "");
        frame.render(&view).expect("CPU render");
        assert_eq!(frame.pixels()[60 * 200 + 100], Color(0, 220, 0));
    }
}

#[cfg(feature = "vulkan")]
#[test]
fn gpu_offscreen_render_matches_cpu_within_tolerance() {
    let view = Custom::from_paint(Scene).build();
    let mut gpu =
        match Frame::with_backend_preference(200, 120, Color(10, 10, 10), BackendPreference::Gpu) {
            Ok(frame) => frame,
            Err(_) => return, // documented outcome on Vulkan-less machines
        };
    let info = gpu.gpu_info();
    assert!(info.available, "GPU backend must report availability");
    assert!(
        !info.device_name.is_empty(),
        "device name from Vulkan properties"
    );
    gpu.render(&view).expect("GPU render");
    assert_eq!(
        gpu.pixels()[60 * 200 + 100],
        Color(0, 220, 0),
        "center rect"
    );
    let square = gpu.pixels()[16 * 200 + 16];
    assert!(
        square.0 >= 250 && square.1 >= 250 && square.2 >= 250,
        "white square (SDF AA): {square:?}"
    );
    let stats = gpu.frame_stats();
    assert!(
        stats.gpu_draw_calls >= 1,
        "rects drawn on GPU (batched): {}",
        stats.gpu_draw_calls
    );
    assert!(stats.gpu_memory_bytes > 0, "GPU resources accounted");
    // Second frame reuses the fence/context safely.
    gpu.render(&view).expect("GPU render 2");
    assert_eq!(gpu.pixels()[60 * 200 + 100], Color(0, 220, 0));

    let mut cpu = Frame::new(200, 120, Color(10, 10, 10)).unwrap();
    cpu.render(&view).unwrap();
    let (mut sum, mut over) = (0u64, 0u64);
    let mut max_err = 0i32;
    for (a, b) in gpu.pixels().iter().zip(cpu.pixels().iter()) {
        for (x, y) in [(a.0, b.0), (a.1, b.1), (a.2, b.2)] {
            let d = (i32::from(x) - i32::from(y)).abs();
            sum += d as u64;
            max_err = max_err.max(d);
            if d > 8 {
                over += 1;
            }
        }
    }
    let samples = (200 * 120 * 3) as u64;
    let mean = sum as f64 / samples as f64;
    assert!(mean < 2.0, "mean channel error {mean} (max {max_err})");
    assert!(
        over * 100 < samples * 2,
        "samples over tolerance 8: {over}/{samples}"
    );
}

/// Mean/max channel error between two equal-length frames.
fn channel_error(gpu_px: &[Color], cpu_px: &[Color]) -> (f64, i32, u64) {
    assert_eq!(gpu_px.len(), cpu_px.len());
    let (mut sum, mut over, mut max_err) = (0u64, 0u64, 0i32);
    for (a, b) in gpu_px.iter().zip(cpu_px.iter()) {
        for (x, y) in [(a.0, b.0), (a.1, b.1), (a.2, b.2)] {
            let d = (i32::from(x) - i32::from(y)).abs();
            sum += d as u64;
            max_err = max_err.max(d);
            if d > 8 {
                over += 1;
            }
        }
    }
    let samples = (gpu_px.len() * 3) as u64;
    (sum as f64 / samples as f64, max_err, over)
}

struct VectorScene;
impl CustomPaint for VectorScene {
    fn measure(&self) -> (usize, usize) {
        (240, 200)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        // Filled circle (coverage mask path, not rect fast path).
        let mut c = Path::new();
        c.add_circle(Point::new(45.0, 45.0), 30.0);
        canvas.draw_path(&c, &Paint::solid(Color(220, 60, 60)));
        // Cubic stroke.
        let mut s = Path::new();
        s.move_to(Point::new(100.0, 80.0));
        s.cubic_to(
            Point::new(140.0, 10.0),
            Point::new(180.0, 110.0),
            Point::new(220.0, 40.0),
        );
        canvas.draw_path(&s, &Paint::stroke(Color(40, 220, 120), 5.0));
        // Rotated (stencil) clip: circle visible only inside.
        canvas.save();
        canvas.translate(kairux::Vector::new(185.0, 55.0));
        canvas.rotate(0.5);
        canvas.clip_rect(Rect::new(-38.0, -16.0, 76.0, 32.0));
        let mut cc = Path::new();
        cc.add_circle(Point::new(0.0, 0.0), 45.0);
        canvas.draw_path(&cc, &Paint::solid(Color(40, 40, 230)));
        canvas.restore();
        // Popped: this rect covers a clip-rejected point.
        canvas.draw_rect(
            Rect::new(195.0, 80.0, 14.0, 14.0),
            &Paint::solid(Color(230, 60, 200)),
        );
    }
}

#[cfg(feature = "vulkan")]
#[test]
fn gpu_vector_and_transformed_clip_match_cpu() {
    let view = Custom::from_paint(VectorScene).build();
    let mut gpu =
        match Frame::with_backend_preference(240, 200, Color(12, 12, 16), BackendPreference::Gpu) {
            Ok(frame) => frame,
            Err(_) => return,
        };
    gpu.render(&view).expect("GPU vector render");
    let info = gpu.gpu_info();
    assert!(info.path_masks >= 3, "masks cached: {}", info.path_masks);
    assert!(
        info.mask_misses >= 3,
        "first frame misses: {}",
        info.mask_misses
    );
    assert!(
        info.vector_triangles >= 6,
        "vector tris: {}",
        info.vector_triangles
    );
    assert_eq!(
        gpu.pixels()[45 * 240 + 45],
        Color(220, 60, 60),
        "circle center"
    );
    assert_eq!(
        gpu.pixels()[57 * 240 + 206],
        Color(40, 40, 230),
        "inside rotated clip"
    );
    assert_eq!(
        gpu.pixels()[87 * 240 + 202],
        Color(230, 60, 200),
        "pop released the clip (pink rect over rejected point)"
    );
    // Second frame: mask cache hits, no re-rasterization.
    gpu.render(&view).expect("GPU vector render 2");
    let info2 = gpu.gpu_info();
    assert!(
        info2.mask_hits >= 3,
        "second frame hits: {}",
        info2.mask_hits
    );
    assert_eq!(info2.mask_misses, info.mask_misses, "no new misses");

    let mut cpu = Frame::new(240, 200, Color(12, 12, 16)).unwrap();
    cpu.render(&view).unwrap();
    let (mean, max_err, over) = channel_error(gpu.pixels(), cpu.pixels());
    assert!(mean < 2.0, "vector mean error {mean} (max {max_err})");
    assert!(
        over * 100 < (240 * 200 * 3) * 2,
        "vector samples over tolerance: {over}"
    );

    // Fractional density: same scene at 1.5x on both backends.
    gpu.resize_with_density_f32(240, 200, 1.5).unwrap();
    cpu.resize_with_density_f32(240, 200, 1.5).unwrap();
    gpu.render(&view).expect("GPU vector at density 1.5");
    cpu.render(&view).unwrap();
    let (mean, max_err, _) = channel_error(gpu.pixels(), cpu.pixels());
    assert!(mean < 2.0, "density 1.5 mean error {mean} (max {max_err})");
}

#[cfg(feature = "vulkan")]
#[test]
fn gpu_text_matches_cpu_and_persists_across_frames() {
    let view = Column::new()
        .child(
            Text::new("Hola GPU 0123 — texto ñandú rápido")
                .size(20.0)
                .color(Color(255, 255, 255))
                .build(),
        )
        .child(
            Text::new("Segunda linea 456")
                .size(14.0)
                .color(Color(255, 220, 120))
                .build(),
        )
        .build();
    let mut gpu =
        match Frame::with_backend_preference(320, 120, Color(10, 10, 10), BackendPreference::Gpu) {
            Ok(frame) => frame,
            Err(_) => return,
        };
    gpu.render(&view).expect("GPU text render");
    let info = gpu.gpu_info();
    assert!(
        info.atlas_glyphs > 0,
        "glyphs in atlas: {}",
        info.atlas_glyphs
    );
    assert!(
        info.atlas_uploads >= 1,
        "atlas uploads: {}",
        info.atlas_uploads
    );
    assert!(
        info.text_draw_calls >= 1,
        "text draws: {}",
        info.text_draw_calls
    );
    let frame1: Vec<Color> = gpu.pixels().to_vec();
    gpu.render(&view).expect("GPU text render 2");
    assert_eq!(
        gpu.pixels(),
        frame1.as_slice(),
        "second frame identical (buffers cleared, cache hits)"
    );
    let mut cpu = Frame::new(320, 120, Color(10, 10, 10)).unwrap();
    cpu.render(&view).unwrap();
    let (mean, max_err, over) = channel_error(gpu.pixels(), cpu.pixels());
    assert!(mean < 2.0, "text mean error {mean} (max {max_err})");
    assert!(
        over * 100 < (320 * 120 * 3) * 2,
        "text over tolerance: {over}"
    );
}

struct BlendScene;
impl CustomPaint for BlendScene {
    fn measure(&self) -> (usize, usize) {
        (80, 60)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        let mut c = Path::new();
        c.add_circle(Point::new(40.0, 30.0), 20.0);
        canvas.draw_path(
            &c,
            &Paint {
                blend_mode: BlendMode::Multiply,
                ..Paint::solid(Color(200, 100, 50))
            },
        );
    }
}

#[cfg(feature = "vulkan")]
#[test]
fn gpu_strict_rejects_unsupported_blend_path() {
    let view = Custom::from_paint(BlendScene).build();
    let mut gpu =
        match Frame::with_backend_preference(80, 60, Color(10, 10, 10), BackendPreference::Gpu) {
            Ok(frame) => frame,
            Err(_) => return,
        };
    let result = gpu.render(&view);
    assert!(
        result.is_err(),
        "strict GPU must reject non-SourceOver path blends explicitly"
    );
}
