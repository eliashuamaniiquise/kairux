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

use kairux::widgets::{Custom, Widget};
use kairux::{BackendPreference, Brush, Color, CustomPaint, Frame, Paint, PaintSink, Point, Rect};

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
