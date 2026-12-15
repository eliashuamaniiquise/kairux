//! Performance Lab screen (Phase 06A): reproducible
//! measurement scenarios plus a live metrics overlay.
//!
//! Scenarios draw through the normal View/Canvas pipeline
//! (no special render path): static primitives, an
//! animated scene driven by the app-owned reveal controller, text
//! and vector paths, a layers/effects mix, and a virtual
//! list. Counts are capped (100 / 1000 / 10000) so a
//! scenario can never lock the device. The overlay reads
//! the same bounded frame history the Runtime records
//! (`DiagnosticsInfo`): no invented FPS, no forced
//! continuous rendering — values refresh on rebuilds
//! (interactions), like the Diagnostics screen.

use crate::core::{
    BlendMode, ColorA, ImageFilter, LayerOptions, Paint, PaintSink, Path, Point, Rect,
};
use crate::material::MaterialTheme;
use crate::widgets::{BuildContext, Column, Custom, Row, Text, VirtualList, Widget, WidgetKey};
use crate::{ButtonId, Color, CustomPaint, ScrollId, View};

use super::diagnostics::{fmt_ms, fmt_opt_ms};
use super::{GalleryApp, responsive_row, section};

/// Scenario indices (GalleryApp::lab_scenario).
pub(crate) const LAB_STATIC: u32 = 0;
pub(crate) const LAB_ANIMATION: u32 = 1;
pub(crate) const LAB_TEXT_PATHS: u32 = 2;
pub(crate) const LAB_LAYERS: u32 = 3;
pub(crate) const LAB_LIST: u32 = 4;

const SCENARIO_NAMES: [&str; 5] = [
    "Static primitives",
    "Animation",
    "Text & paths",
    "Layers & effects",
    "Virtual list",
];

const PANEL_W: f32 = 340.0;
const PANEL_H: f32 = 180.0;

fn panel_bg(canvas: &mut dyn PaintSink) {
    canvas.draw_rounded_rect(
        Rect::new(0.0, 0.0, PANEL_W, PANEL_H),
        12.0,
        &Paint::solid(Color(16, 26, 38)),
    );
}

struct StaticPaint {
    count: usize,
}

impl CustomPaint for StaticPaint {
    fn measure(&self) -> (usize, usize) {
        (PANEL_W as usize, PANEL_H as usize)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        panel_bg(canvas);
        let cols = 34.0f32;
        let cell = 9.0f32;
        for i in 0..self.count.min(10_000) {
            let col = (i as f32) % cols;
            let row = (i as f32 / cols).floor();
            let color = match i % 4 {
                0 => Color(255, 140, 60),
                1 => Color(15, 213, 192),
                2 => Color(139, 92, 246),
                _ => Color(59, 165, 245),
            };
            canvas.draw_rounded_rect(
                Rect::new(6.0 + col * (cell + 1.0), 6.0 + row * (cell + 1.0), 7.0, 7.0),
                2.0,
                &Paint::solid(color),
            );
        }
    }
}

struct AnimPaint {
    count: usize,
    progress: f32,
}

impl CustomPaint for AnimPaint {
    fn measure(&self) -> (usize, usize) {
        (PANEL_W as usize, PANEL_H as usize)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        panel_bg(canvas);
        let n = self.count.min(200);
        for i in 0..n {
            let phase = (i as f32) * 0.7 + self.progress * 10.0;
            let x = 20.0 + ((phase.sin() * 0.5 + 0.5) * (PANEL_W - 40.0));
            let y = 20.0 + ((i % 10) as f32) * 15.0;
            canvas.draw_circle(Point::new(x, y), 5.0, &Paint::solid(Color(255, 140, 60)));
        }
    }
}

struct TextPathsPaint {
    count: usize,
}

impl CustomPaint for TextPathsPaint {
    fn measure(&self) -> (usize, usize) {
        (PANEL_W as usize, PANEL_H as usize)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        panel_bg(canvas);
        let n = self.count.min(400);
        for i in 0..n {
            let y = 16.0 + ((i % 16) as f32) * 10.0;
            let x = 10.0 + ((i / 16) as f32) * 14.0;
            let mut path = Path::new();
            path.move_to(Point::new(x, y + 6.0));
            path.line_to(Point::new(x + 8.0, y));
            path.line_to(Point::new(x + 12.0, y + 6.0));
            path.close();
            canvas.draw_path(&path, &Paint::solid(Color(15, 213, 192)));
        }
    }
}

struct LayersPaint {
    count: usize,
}

impl CustomPaint for LayersPaint {
    fn measure(&self) -> (usize, usize) {
        (PANEL_W as usize, PANEL_H as usize)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        panel_bg(canvas);
        let n = (self.count / 100).clamp(1, 24);
        for i in 0..n {
            let x = 10.0 + ((i % 6) as f32) * 54.0;
            let y = 12.0 + (((i / 6) as f32) * 52.0);
            let filter = if i % 3 == 0 {
                ImageFilter::GaussianBlur { sigma: 2.0 }
            } else if i % 3 == 1 {
                ImageFilter::DropShadow {
                    color: ColorA::new(0, 0, 0, 160),
                    offset: crate::core::Vector::new(4.0, 6.0),
                    blur_sigma: 3.0,
                    spread: 0.0,
                }
            } else {
                ImageFilter::GaussianBlur { sigma: 1.0 }
            };
            canvas.save_layer_with_bounds(
                Rect::new(x, y, 44.0, 40.0),
                &LayerOptions::default()
                    .with_opacity(220)
                    .with_filter(filter)
                    .with_blend_mode(if i % 4 == 0 {
                        BlendMode::Multiply
                    } else {
                        BlendMode::SourceOver
                    }),
            );
            canvas.draw_rounded_rect(
                Rect::new(x, y, 44.0, 40.0),
                8.0,
                &Paint::solid(Color(59, 165, 245)),
            );
            canvas.restore_layer();
        }
    }
}

/// Sparkline of retained frame totals (ms): bars scaled to
/// 50 ms, with budget lines at 16.7 ms (60 Hz) and 8.3 ms
/// (120 Hz). Pure recording — the history itself is the
/// Runtime's bounded ring, snapshotted into DiagnosticsInfo.
struct SparklinePaint {
    totals_ms: Vec<f32>,
}

impl CustomPaint for SparklinePaint {
    fn measure(&self) -> (usize, usize) {
        (PANEL_W as usize, 90)
    }
    fn paint(&self, canvas: &mut dyn PaintSink) {
        canvas.draw_rounded_rect(
            Rect::new(0.0, 0.0, PANEL_W, 90.0),
            10.0,
            &Paint::solid(Color(13, 20, 32)),
        );
        let max_ms = 50.0f32;
        for (ms, color) in [(16.7f32, Color(255, 176, 32)), (8.3, Color(79, 209, 197))] {
            let y = 84.0 - (ms / max_ms) * 76.0;
            canvas.draw_rect(Rect::new(4.0, y, PANEL_W - 8.0, 1.0), &Paint::solid(color));
        }
        let n = self.totals_ms.len().min(160) as f32;
        if n > 0.0 {
            let bar_w = (PANEL_W - 8.0) / n;
            let start = self.totals_ms.len() - n as usize;
            for (i, total) in self.totals_ms.iter().skip(start).enumerate() {
                let h = (*total / max_ms * 76.0).clamp(1.0, 76.0);
                let over = *total > 16.7;
                canvas.draw_rect(
                    Rect::new(4.0 + i as f32 * bar_w, 84.0 - h, (bar_w * 0.7).max(1.0), h),
                    &Paint::solid(if over {
                        Color(255, 90, 90)
                    } else {
                        Color(59, 165, 245)
                    }),
                );
            }
        }
    }
}

pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let d_owned = ctx.diagnostics().clone();
    let d = &d_owned;
    let row = |label: &str, value: String| {
        Text::new(format!("{label}: {value}"))
            .color(theme.colors.on_surface)
            .wrap(crate::TextWrap::Word)
    };
    let scenario = *app.lab_scenario.get();
    let count = *app.lab_count.get();
    let ink = theme.colors.on_surface;

    let scenario_button = |index: usize, name: &str| {
        let id = ButtonId(1001 + index as u64);
        let label = if scenario as usize == index {
            format!("> {name}")
        } else {
            name.to_string()
        };
        theme.filled_tonal_button(id, label)
    };
    let controls = Column::new()
        .spacing(6)
        .child(responsive_row(
            ctx,
            vec![
                scenario_button(0, SCENARIO_NAMES[0]),
                scenario_button(1, SCENARIO_NAMES[1]),
                scenario_button(2, SCENARIO_NAMES[2]),
            ],
        ))
        .child(responsive_row(
            ctx,
            vec![
                scenario_button(3, SCENARIO_NAMES[3]),
                scenario_button(4, SCENARIO_NAMES[4]),
                theme.filled_tonal_button(
                    ButtonId(1022),
                    match *app.lab_vector_mode.get() {
                        1 => "Vector: GPU",
                        2 => "Vector: Hybrid",
                        _ => "Vector: Auto",
                    },
                ),
            ],
        ));

    let counts = responsive_row(
        ctx,
        vec![
            theme.filled_tonal_button(ButtonId(1011), "100"),
            theme.filled_tonal_button(ButtonId(1012), "1000"),
            theme.filled_tonal_button(ButtonId(1013), "10000"),
            theme.filled_tonal_button(
                ButtonId(1020),
                if *app.lab_overlay.get() {
                    "Overlay: on"
                } else {
                    "Overlay: off"
                },
            ),
            theme.filled_tonal_button(ButtonId(1021), "Run animation"),
        ],
    );

    let scenario_view: View = match scenario {
        LAB_ANIMATION => {
            let progress = app.reveal.curved_progress();
            Custom::from_paint(AnimPaint { count, progress }).build()
        }
        LAB_TEXT_PATHS => Custom::from_paint(TextPathsPaint { count }).build(),
        LAB_LAYERS => Custom::from_paint(LayersPaint { count }).build(),
        LAB_LIST => VirtualList::new(WidgetKey::new("perf-lab", "list"), ScrollId(60))
            .item_count(count)
            .item_height(44)
            .height(240)
            .overscan(3)
            .item_builder(move |index, _ctx| {
                Row::new()
                    .spacing(8)
                    .cross_alignment(crate::CrossAxisAlignment::Center)
                    .child(Text::new(format!("Element {index}")))
                    .build()
            })
            .build(ctx),
        _ => Custom::from_paint(StaticPaint { count }).build(),
    };

    let mut column = Column::new().spacing(16).stretch().child(section(
        theme,
        "Performance Lab",
        "Reproducible measurement scenarios through the normal pipeline. \
             Metrics come from the Runtime frame history and backend diagnostics \
             snapshot — interact (or press Run animation) to refresh them. \
             Counts are capped so no scenario can lock the device.",
        Column::new()
            .spacing(10)
            .child(controls.build())
            .child(counts.build())
            .child(scenario_view)
            .child(Text::new(format!(
                "Scenario: {} · elements: {}",
                SCENARIO_NAMES[(scenario as usize).min(SCENARIO_NAMES.len() - 1)],
                count
            )))
            .build(),
    ));

    if *app.lab_overlay.get() {
        let gpu_exec = fmt_opt_ms(d.gpu_execution_ms, "— (unavailable)");
        let acquire = fmt_opt_ms(d.gpu_acquire_ms, "— (mirror mode)");
        column = column.child(section(
            theme,
            "Performance overlay",
            "Live snapshot of the last frames. 60 Hz budget = 16.7 ms, \
             120 Hz budget = 8.3 ms (amber/cyan lines in the graph). \
             Frame totals are wall time of the whole render call; \
             GPU execution is device timestamp time, not submission.",
            Column::new()
                .spacing(4)
                .child(row("Backend (effective)", d.backend.clone()))
                .child(row("Backend (requested)", d.backend_requested.clone()))
                .child(row(
                    "Frame total (last)",
                    format!("{:.3} ms", d.frame_total_ms),
                ))
                .child(row(
                    "Frame total median / p95 / p99",
                    format!(
                        "{:.3} / {:.3} / {:.3} ms",
                        d.history_median_ms, d.history_p95_ms, d.history_p99_ms
                    ),
                ))
                .child(row(
                    "History (frames, slow>33ms, jitter)",
                    format!(
                        "{} frames, {} slow, {:.3} ms",
                        d.history_count, d.history_slow_frames, d.history_jitter_ms
                    ),
                ))
                .child(row(
                    "Layout / composition / raster",
                    format!(
                        "{} / {} / {}",
                        fmt_ms(d.layout_ms),
                        fmt_ms(d.composition_ms),
                        fmt_ms(d.raster_ms)
                    ),
                ))
                .child(row("GPU execution (timestamps)", gpu_exec))
                .child(row(
                    "Acquire / present (CPU)",
                    format!("{acquire} / {:.3} ms", d.gpu_present_ms),
                ))
                .child(row("Draw calls", d.gpu_draw_calls.to_string()))
                .child(row(
                    "Reconciled/unchanged/updated",
                    format!(
                        "{}/{}/{}",
                        d.recon_visited, d.recon_unchanged, d.recon_updated
                    ),
                ))
                .child(row(
                    "Inserted/removed/replaced/reordered",
                    format!(
                        "{}/{}/{}/{}",
                        d.recon_inserted, d.recon_removed, d.recon_replaced, d.recon_reordered
                    ),
                ))
                .child(row(
                    "Layout cache hits/misses",
                    format!("{}/{}", d.layout_cache_hits, d.layout_cache_misses),
                ))
                .child(row(
                    "Damage regions/area/full",
                    format!(
                        "{} / {:.1}% / {}",
                        d.damage_regions,
                        d.damage_area_percent,
                        if d.damage_full { "yes" } else { "no" }
                    ),
                ))
                .child(row(
                    "Partial raster (real)",
                    if d.partial_raster {
                        "yes".to_string()
                    } else {
                        "no this frame".to_string()
                    },
                ))
                .child(row(
                    "Reused frame / commands reused/executed",
                    format!(
                        "{} / {} / {}",
                        if d.reused_frame { "yes" } else { "no" },
                        d.commands_reused,
                        d.commands_executed
                    ),
                ))
                .child(row(
                    "Layer cache hits/misses (retained)",
                    format!(
                        "{}/{} ({})",
                        d.layer_cache_hits, d.layer_cache_misses, d.retained_layers
                    ),
                ))
                .child(row(
                    "Retained commands",
                    format!("{} ({} B)", d.retained_commands, d.retained_bytes),
                ))
                .child(row(
                    "Vector coverage mode / compute",
                    format!(
                        "{} / {}",
                        d.vector_mode,
                        if d.vector_compute_supported {
                            "yes"
                        } else {
                            "no"
                        }
                    ),
                ))
                .child(row(
                    "Vector jobs GPU/hybrid (fallbacks)",
                    format!(
                        "{}/{} ({})",
                        d.vector_jobs_gpu, d.vector_jobs_hybrid, d.vector_fallbacks
                    ),
                ))
                .child(row(
                    "Vector dispatches / edges / geometry bytes",
                    format!(
                        "{} / {} / {}",
                        d.vector_dispatches, d.vector_edges, d.vector_geometry_bytes
                    ),
                ))
                .child(row(
                    "Vector geometry prep / coverage submit (ms)",
                    format!(
                        "{:.3} / {:.3}",
                        d.vector_geometry_duration.as_secs_f64() * 1e3,
                        d.vector_coverage_duration.as_secs_f64() * 1e3
                    ),
                ))
                .child(row(
                    "Frames requested/executed/presented/skipped",
                    format!(
                        "{}/{}/{}/{}",
                        d.frames_requested,
                        d.frames_executed,
                        d.frames_presented,
                        d.gpu_frames_skipped
                    ),
                ))
                .child(row(
                    "Build / event (last)",
                    format!("{} / {}", fmt_ms(d.build_ms), fmt_ms(d.event_ms)),
                ))
                .child(row(
                    "Regional builds (root/regional/fallbacks)",
                    format!(
                        "{}/{} ({})",
                        d.root_build_executions, d.regional_build_executions, d.root_fallbacks
                    ),
                ))
                .child(row(
                    "Animations registered/active (scheduler)",
                    format!(
                        "{}/{} ({})",
                        d.animation_registry_total,
                        d.animation_registry_active,
                        if d.scheduler_animation_active {
                            "active"
                        } else {
                            "idle"
                        }
                    ),
                ))
                .child(row(
                    "GPU prep/record/fence/readback (CPU ms)",
                    format!(
                        "{} / {} / {} / {}",
                        fmt_ms(d.gpu_prep_ms),
                        fmt_ms(d.gpu_record_ms),
                        fmt_ms(d.gpu_fence_wait_ms),
                        fmt_ms(d.gpu_readback_ms)
                    ),
                ))
                .child(row(
                    "GPU execution submission",
                    match d.gpu_execution_submission {
                        Some(submission) => format!("submission {submission}"),
                        None => "— (unavailable)".to_string(),
                    },
                ))
                .child(row(
                    "History mean / GPU samples missing",
                    format!("{} / {}", fmt_ms(d.history_mean_ms), d.history_gpu_missing),
                ))
                .child(row(
                    "GPU memory (held / peak)",
                    format!("{} B / {} B", d.gpu_memory_bytes, d.gpu_memory_peak_bytes),
                ))
                .child(row(
                    "Memory fb/vertex/atlas/textures/masks/pool",
                    format!(
                        "{} / {} / {} / {} / {} / {} B",
                        d.gpu_mem_framebuffer_bytes,
                        d.gpu_mem_vertex_bytes,
                        d.gpu_mem_atlas_bytes,
                        d.gpu_mem_texture_bytes,
                        d.gpu_mem_mask_bytes,
                        d.gpu_mem_pool_bytes
                    ),
                ))
                .child(row(
                    "Layers completed / depth",
                    format!("{} / {}", d.gpu_layers_completed, d.gpu_layer_depth_max),
                ))
                .child(row(
                    "Atlas glyphs / pages",
                    format!("{} / {}", d.gpu_atlas_glyphs, d.gpu_atlas_pages),
                ))
                .child(row("Texture cache entries", d.gpu_textures.to_string()))
                .child(
                    Custom::from_paint(SparklinePaint {
                        totals_ms: d.history_totals_ms.iter().map(|v| *v as f32).collect(),
                    })
                    .build(),
                )
                .child(Text::new("Frame totals (oldest to newest, max 50 ms scale)").color(ink))
                .build(),
        ));
    }

    column.build()
}
