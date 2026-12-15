use super::GalleryApp;
use super::section;

/// Shared millisecond formatting for diagnostic surfaces
/// (M09.3: one representation for common metrics).
pub(super) fn fmt_ms(value: f64) -> String {
    format!("{value:.3} ms")
}

/// Optional-metric formatting: unavailable stays explicit,
/// never rendered as a real zero measurement.
pub(super) fn fmt_opt_ms(value: Option<f64>, unavailable: &str) -> String {
    match value {
        Some(value) => fmt_ms(value),
        None => unavailable.to_string(),
    }
}
use crate::ButtonId;
use crate::View;
use crate::material::MaterialTheme;
use crate::widgets::{BuildContext, Button, Column, Text, WidgetKey};

#[derive(Default)]
struct RuntimeDiagState {
    on: bool,
}

/// Pantalla de diagnóstico: solo métricas reales del Runtime
/// de esta construcción (ver `DiagnosticsInfo`). Sin FPS
/// inventados ni refresco permanente: los valores se capturan
/// al construir la raíz (navegar o tocar un botón reconstruye).
pub(super) fn build(app: &GalleryApp, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
    let _ = app;
    let runtime_key = WidgetKey::new("gallery-diag", "runtime");
    let runtime_on = ctx
        .state::<RuntimeDiagState>(&runtime_key, RuntimeDiagState::default)
        .on;
    ctx.bind_button(
        ButtonId(1901),
        runtime_key.clone(),
        |state: &mut RuntimeDiagState| {
            state.on = !state.on;
            true
        },
    );
    ctx.set_runtime_inspection_enabled(runtime_on);
    let runtime_snapshot = ctx.runtime_snapshot().cloned();
    let d = ctx.diagnostics();
    let row = |label: &str, value: String| {
        Text::new(format!("{label}: {value}"))
            .color(theme.colors.on_surface)
            .wrap(crate::TextWrap::Word)
    };

    Column::new()
        .spacing(16)
        .stretch()
        .child(section(
            theme,
            "Dimensiones y densidad",
            "Tamaños lógicos y físicos reales del frame; densidad fraccionaria aplicada una vez.",
            Column::new()
                .spacing(4)
                .child(row("Lógico", format!("{}×{}", d.logical_width, d.logical_height)))
                .child(row("Físico", format!("{}×{}", d.physical_width, d.physical_height)))
                .child(row("Densidad", format!("{:.2}", d.density)))
                .child(row("Framebuffer RGB24", format!("{} B", d.framebuffer_bytes))),
        ))
        .child(section(
            theme,
            "Pipeline gráfico (Graphics Diagnostics)",
            "Comandos de la DisplayList y tiempos por fase del último frame (layout, composición y rasterización en el backend activo).",
            Column::new()
                .spacing(4)
                .child(row("Backend", d.backend.clone()))
                .child(row("Comandos de dibujo", d.draw_commands.to_string()))
                .child(row("DisplayList retenida", format!("{} B", d.display_list_bytes)))
                .child(row("Layout", format!("{:.3} ms", d.layout_ms)))
                .child(row("Composición", format!("{:.3} ms", d.composition_ms)))
                .child(row("Rasterización", format!("{:.3} ms", d.raster_ms)))
                .child(row("Frame total (último)", format!("{:.3} ms", d.frame_total_ms)))
                .child(row("Build de la app (último)", format!("{:.3} ms", d.build_ms)))
                .child(row("Evento (último)", format!("{:.3} ms", d.event_ms)))
                .child(row("Historial (frames)", d.history_count.to_string()))
                .child(row("Reconciliación visitados/iguales/act.", format!("{}/{}/{}", d.recon_visited, d.recon_unchanged, d.recon_updated)))
                .child(row("Reconciliación ins./elim./sust./reord.", format!("{}/{}/{}/{}", d.recon_inserted, d.recon_removed, d.recon_replaced, d.recon_reordered)))
                .child(row("Keys duplicadas (último rebuild)", d.recon_duplicates.to_string()))
                .child(row("Layout caché hits/misses", format!("{}/{}", d.layout_cache_hits, d.layout_cache_misses)))
                .child(row("Daño: regiones / área / completo", format!("{} / {:.1}% / {}", d.damage_regions, d.damage_area_percent, if d.damage_full { "sí" } else { "no" })))
                .child(row("Rasterización parcial real", if d.partial_raster { "sí".to_string() } else { "no este frame".to_string() }))
                .child(row("Requested plan / executed plan", format!("{} / {}", d.requested_plan, d.executed_plan)))
                .child(row("Fallback reason", d.fallback_reason.clone()))
                .child(row("Commands scanned / executed / skipped", format!("{}/{}/{}", d.commands_scanned, d.commands_executed, d.commands_skipped)))
                .child(row("Damage pixels", d.damage_pixels.to_string()))
                .child(row("Retained evictions / target generation", format!("{}/{}", d.retained_evictions, d.render_target_generation)))
                .child(row("GPU submissions / layer alloc failures", format!("{}/{}", d.gpu_submissions, d.layer_alloc_failures)))
                .child(row("Coverage SSBO bytes", format!("{} B", d.coverage_ssbo_bytes)))
                .child(row("Backdrop snapshot bytes (CPU)", format!("{} B", d.backdrop_snapshot_bytes)))
                .child(row("Historial mediana / p95 / p99", format!("{:.3} / {:.3} / {:.3} ms", d.history_median_ms, d.history_p95_ms, d.history_p99_ms)))
                .child(row("Historial min / max / jitter", format!("{:.3} / {:.3} / {:.3} ms", d.history_min_ms, d.history_max_ms, d.history_jitter_ms)))
                .child(row("Frames lentos (>33 ms, historial)", d.history_slow_frames.to_string()))
                .child(row("Frames pedidos/ejecutados/presentados", format!("{}/{}/{}", d.frames_requested, d.frames_executed, d.frames_presented))),
        ))
        .child(section(
            theme,
            "Capas y efectos (Layers & Effects)",
            "Contadores reales del backend: capas anidadas, superficies intermedias del pool y tiempos de composición/filtrado del último frame.",
            Column::new()
                .spacing(4)
                .child(row("Capas activas máx.", d.layers_active_max.to_string()))
                .child(row("Capas completadas", d.layers_completed.to_string()))
                .child(row("Superficies asignadas (sesión)", d.surfaces_allocated.to_string()))
                .child(row("Superficies reutilizadas (sesión)", d.surfaces_reused.to_string()))
                .child(row("Memoria intermedia", format!("{} B", d.intermediate_bytes)))
                .child(row("Memoria intermedia pico", format!("{} B", d.peak_intermediate_bytes)))
                .child(row("Composición de capas", format!("{:.3} ms", d.layer_composite_ms)))
                .child(row("Filtrado (blur/sombras)", format!("{:.3} ms", d.filter_ms)))
                .child(row("Píxeles procesados", d.pixels_processed.to_string())),
        ))
        .child(section(
            theme,
            "GPU (Vulkan, experimental)",
            if d.gpu_available {
                "Backend Vulkan activo: primitivas, gradientes, imágenes, texto (atlas de glifos), vectores (máscaras de cobertura), capas con filtros/máscaras/sombras y blend modes en GPU; presentación nativa (Xlib en Linux, ANativeWindow en Android) cuando la ventana la acepta y readback explícito en modo espejo. Tiempo de envío = CPU en vkQueueSubmit, no tiempo de ejecución GPU."
            } else {
                "El backend activo es CPU. El backend Vulkan (feature `vulkan`) renderiza en GPU con readback o presentación nativa; Auto selecciona CPU hasta alcanzar paridad."
            },
            Column::new()
                .spacing(4)
                .child(row("Dispositivo GPU", if d.gpu_available { d.gpu_device_name.clone() } else { "—".to_string() }))
                .child(row("Tipo de GPU", if d.gpu_available { d.gpu_device_type.clone() } else { "—".to_string() }))
                .child(row("API Vulkan", if d.gpu_available { d.gpu_api_version.clone() } else { "—".to_string() }))
                .child(row("Draw calls GPU", d.gpu_draw_calls.to_string()))
                .child(row("Memoria GPU", format!("{} B", d.gpu_memory_bytes)))
                .child(row("Envío GPU (submit)", fmt_ms(d.gpu_submit_ms)))
                .child(row("Preparación GPU (prep)", fmt_ms(d.gpu_prep_ms)))
                .child(row("Grabación GPU (record)", fmt_ms(d.gpu_record_ms)))
                .child(row("Espera de fence (CPU)", fmt_ms(d.gpu_fence_wait_ms)))
                .child(row("Readback GPU (CPU)", fmt_ms(d.gpu_readback_ms)))
                .child(row("Errores GPU (sesión)", d.gpu_errors.to_string()))
                .child(row("Envío medido (timestamps)", match d.gpu_execution_submission {
                    Some(submission) => format!("submission {submission}"),
                    None => "— (no disponible)".to_string(),
                }))
                .child(row("Tiempo GPU (timestamps)", format!("{:.3} ms", d.gpu_time_ms)))
                .child(row("Presentación", if d.gpu_present_mode.is_empty() { "—".to_string() } else { d.gpu_present_mode.clone() }))
                .child(row("Imágenes de swapchain", d.gpu_swapchain_images.to_string()))
                .child(row("Frames in flight", d.gpu_frames_in_flight.to_string()))
                .child(row("Formato de superficie", if d.gpu_surface_format.is_empty() { "—".to_string() } else { d.gpu_surface_format.clone() }))
                .child(row("Transform de superficie", if d.gpu_surface_transform.is_empty() { "—".to_string() } else { d.gpu_surface_transform.clone() }))
                .child(row("Recreaciones de swapchain", d.gpu_swapchain_recreations.to_string()))
                .child(row("Backend solicitado", if d.backend_requested.is_empty() { "—".to_string() } else { d.backend_requested.clone() }))
                .child(row("Backend efectivo", d.backend.clone()))
                .child(row("Batches (último frame)", d.gpu_batches.to_string()))
                .child(row("Texturas en caché", d.gpu_textures.to_string()))
                .child(row("Aciertos/fallos de caché", format!("{}/{}", d.gpu_texture_hits, d.gpu_texture_misses)))
                .child(row("Páginas del atlas de glifos", d.gpu_atlas_pages.to_string()))
                .child(row("Glifos en el atlas", d.gpu_atlas_glyphs.to_string()))
                .child(row("Aciertos/fallos del atlas", format!("{}/{}", d.gpu_atlas_hits, d.gpu_atlas_misses)))
                .child(row("Draws de texto (último frame)", d.gpu_text_draw_calls.to_string()))
                .child(row("Máscaras vectoriales en caché", d.gpu_path_masks.to_string()))
                .child(row("Aciertos/fallos de máscaras", format!("{}/{}", d.gpu_mask_hits, d.gpu_mask_misses)))
                .child(row("Triángulos vectoriales (último frame)", d.gpu_vector_triangles.to_string()))
                .child(row("Rasterización de máscaras", format!("{:.3} ms", d.gpu_tessellation_duration.as_secs_f64() * 1e3)))
                .child(row("Capas completadas (GPU)", d.gpu_layers_completed.to_string()))
                .child(row("Profundidad máx. de capas", d.gpu_layer_depth_max.to_string()))
                .child(row("Pases de efecto (último frame)", d.gpu_effect_passes.to_string()))
                .child(row("Targets asignados/reutilizados", format!("{}/{}", d.gpu_targets_allocated, d.gpu_targets_reused)))
                .child(row("Memoria de targets (uso/retenida/pendiente/pico)", format!("{} / {} / {} / {} B", d.gpu_target_bytes_in_use, d.gpu_target_bytes_retained, d.gpu_target_bytes_pending, d.gpu_target_bytes_peak)))
                .child(row("Blur GPU (timestamps)", format!("{:.3} ms", d.gpu_blur_duration.as_secs_f64() * 1e3)))
                .child(row("Sombras GPU (timestamps)", format!("{:.3} ms", d.gpu_shadow_duration.as_secs_f64() * 1e3)))
                .child(row("Máscaras GPU (timestamps)", format!("{:.3} ms", d.gpu_mask_duration.as_secs_f64() * 1e3)))
                .child(row("Backdrop GPU (timestamps)", format!("{:.3} ms", d.gpu_backdrop_duration.as_secs_f64() * 1e3)))
                .child(row("Composición GPU (timestamps)", format!("{:.3} ms", d.gpu_composite_duration.as_secs_f64() * 1e3)))
                .child(row("Copias ping-pong (frame/total)", format!("{}/{}", d.gpu_text_segment_copies_frame, d.gpu_text_segment_copies)))
                .child(row("Bytes ping-pong (total)", format!("{} B", d.gpu_text_segment_bytes)))
                .child(row("Sets de descriptores vivos", d.gpu_descriptor_sets_live.to_string()))
                .child(row("Ops. no soportadas (GPU)", if d.gpu_unsupported_ops.is_empty() { "—".to_string() } else { d.gpu_unsupported_ops.clone() }))
                .child(row("Ejecución GPU (timestamps)", match d.gpu_execution_ms { Some(v) => format!("{v:.3} ms"), None => "— (no disponible)".to_string() }))
                .child(row("Adquirir swapchain (CPU)", match d.gpu_acquire_ms { Some(v) => format!("{v:.3} ms"), None => "— (modo espejo)".to_string() }))
                .child(row("Presentar (CPU)", format!("{:.3} ms", d.gpu_present_ms)))
                .child(row("Frames omitidos (acquire)", d.gpu_frames_skipped.to_string()))
                .child(row("Memoria framebuffer", format!("{} B", d.gpu_mem_framebuffer_bytes)))
                .child(row("Memoria vértices/staging", format!("{} B", d.gpu_mem_vertex_bytes)))
                .child(row("Memoria atlas", format!("{} B", d.gpu_mem_atlas_bytes)))
                .child(row("Memoria texturas / máscaras", format!("{} B / {} B", d.gpu_mem_texture_bytes, d.gpu_mem_mask_bytes)))
                .child(row("Memoria pool de targets", format!("{} B", d.gpu_mem_pool_bytes)))
                .child(row("Pico de memoria GPU (sesión)", format!("{} B", d.gpu_memory_peak_bytes)))
                .child(row("Presupuesto agregado GPU", format!("{} B{}", d.gpu_budget_aggregate_bytes, if d.gpu_budget_exceeded { " (EXCEDIDO)" } else { "" })))
                .child(row("Targets destruidos (pool)", d.gpu_targets_destroyed.to_string()))
                .child(row("Misses de reutilización (pool)", d.gpu_pool_reuse_misses.to_string()))
                .child(row("Caché de capas hits/misses", format!("{}/{}", d.layer_cache_hits, d.layer_cache_misses)))
                .child(row("Capas retenidas", d.retained_layers.to_string()))
                .child(row("Comandos retenidos (bytes)", format!("{} ({} B)", d.retained_commands, d.retained_bytes)))
                .child(row("Cobertura vectorial (modo/compute)", format!("{} / {}", d.vector_mode, if d.vector_compute_supported { "sí" } else { "no" })))
                .child(row("Jobs vectoriales GPU/híbridos (fallbacks)", format!("{}/{} ({})", d.vector_jobs_gpu, d.vector_jobs_hybrid, d.vector_fallbacks)))
                .child(row("Dispatches/edges vectoriales", format!("{} / {}", d.vector_dispatches, d.vector_edges))),
        ))
        .child(section(
            theme,
            "Caché tipográfica",
            "Entradas retenidas e hits/misses acumulados del FontManager.",
            Column::new()
                .spacing(4)
                .child(row("Entradas", d.glyph_entries.to_string()))
                .child(row("Bytes en caché", d.glyph_used_bytes.to_string()))
                .child(row("Hits", d.glyph_hits.to_string()))
                .child(row("Misses", d.glyph_misses.to_string())),
        ))
        .child(section(
            theme,
            "Runtime",
            "Ciclo de vida, invalidación pendiente y estado local (antes/reclamados en esta construcción).",
            Column::new()
                .spacing(4)
                .child(row("Ciclo de vida", d.lifecycle.clone()))
                .child(row("Invalidación pendiente", d.pending_invalidation.clone()))
                .child(row("Estados retenidos antes", d.retained_states.to_string()))
                .child(row("Reclamados en esta construcción", ctx.claimed_count().to_string()))
                .child(row("Plataforma", format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH)))
                .child(row("Renderer", if d.gpu_available { format!("Vulkan ({})", d.gpu_device_name) } else { "Software propio (CPU, sin GPU)".to_string() })),
        ))
        .child(section(
            theme,
            "Reconstrucción regional, animación y gestos",
            "Contadores del planificador regional (RT-22), del registro de animaciones y de la actividad de gestos/scroll del Runtime.",
            Column::new()
                .spacing(4)
                .child(row("Builds raíz / regionales", format!("{}/{}", d.root_build_executions, d.regional_build_executions)))
                .child(row("Boundaries invalidados/reconstruidos/fusionados", format!("{}/{}/{}", d.invalidated_boundaries, d.rebuilt_boundaries, d.coalesced_rebuild_requests)))
                .child(row("Fallbacks a raíz", format!("{} ({})", d.root_fallbacks, d.last_root_fallback_reason.clone().unwrap_or_else(|| "—".to_string()))))
                .child(row("Boundaries retenidos / suscripciones regionales", format!("{} / {}", d.active_retained_factories, d.active_regional_subscriptions)))
                .child(row("Animaciones registradas / activas", format!("{} / {}", d.animation_registry_total, d.animation_registry_active)))
                .child(row("Scheduler con deadline de animación", if d.scheduler_animation_active { "sí".to_string() } else { "no".to_string() }))
                .child(row("Gestos aceptados/rechazados/cancelados", format!("{}/{}/{}", d.accepted_gestures, d.rejected_gestures, d.cancelled_pointer_sequences)))
                .child(row("Contactos/arenas activos", format!("{} / {}", d.active_pointer_contacts, d.active_gesture_arenas)))
                .child(row("Actividades de scroll / flings", format!("{} / {}", d.active_scroll_activities, d.fling_executions)))
                .child(row("Filas virtualizadas construidas (último build)", d.virtualized_items_constructed.to_string()))
                .child(row("Foco actual", d.focused_widget.clone().unwrap_or_else(|| "—".to_string()))),
        ))
        .child(section(
            theme,
            "Runtime y memoria (snapshot)",
            "Contabilidad de solo lectura del Runtime (M09.4): conteos exactos del registro y tamaños registrados; las estimaciones se marcan como tales. Sin payloads ni claves crudas.",
            {
                let mut column = Column::new().spacing(4);
                column = column.child(
                    Button::new(if runtime_on {
                        "Runtime/Memory snapshot: ON"
                    } else {
                        "Runtime/Memory snapshot: OFF"
                    })
                    .id(ButtonId(1901)),
                );
                match &runtime_snapshot {
                    Some(snap) => {
                        column = column
                            .child(row("Estados retenidos", snap.state_entries.to_string()))
                            .child(row("Reclamados por GC (sesión)", snap.gc_reclaimed_total.to_string()))
                            .child(row("Scopes (id local: entradas)", snap.scopes.iter().take(6).map(|s| format!("#{}:{}", s.scope_id, s.entries)).collect::<Vec<_>>().join(", ")))
                            .child(row("Reclamados en raíz", snap.root_claimed_entries.to_string()))
                            .child(row("Regiones retenidas", format!("{} ({})", snap.retained_regions.len(), snap.retained_regions.iter().take(6).map(|r| format!("#{}:{}/{}/{}", r.region_id, r.claimed, r.callbacks, r.animations)).collect::<Vec<_>>().join(", "))))
                            .child(row("Suscripciones (total/regionales)", format!("{}/{}", snap.subscriptions_total, snap.subscriptions_regional)))
                            .child(row("Animaciones (total/activas)", format!("{}/{} (scheduler {})", snap.animations_total, snap.animations_active, if snap.scheduler_animation_active { "activo" } else { "inactivo" })))
                            .child(row("Scroll (controladores/actividades)", format!("{}/{}", snap.scroll_controllers, snap.scroll_activities_active)))
                            .child(row("Gestos (detectores/bindings/contactos)", format!("{}/{}/{}", snap.gesture_detectors, snap.gesture_bindings, snap.pointer_contacts)))
                            .child(row("Foco (destinos/presente)", format!("{}/{}", snap.focus_destinations, if snap.focused_present { "sí" } else { "no" })))
                            .child(row("Tareas (enviadas/entregadas)", format!("{}/{}", snap.tasks_submitted, snap.tasks_delivered)))
                            .child(row("Tareas (corriendo/en cola/pendientes)", format!("{}/{}/{}", snap.tasks_running, snap.tasks_queued, snap.tasks_pending_delivery)))
                            .child(row("Rutas preservadas (offstage)", snap.preserved_route_entries.to_string()))
                            .child(row("Memoria glifos (exacto registrado)", format!("{} B", snap.glyph_cache_bytes)))
                            .child(row("Framebuffer (estimado)", format!("{} B", snap.framebuffer_bytes_estimate)))
                            .child(row("Comandos retenidos (estimado)", format!("{} B", snap.retained_commands_bytes_estimate)))
                            .child(row("DisplayList capacidad", format!("{} B", snap.display_list_capacity_bytes)))
                            .child(row("Superficies intermedias (actual)", format!("{} B", snap.intermediate_bytes)))
                            .child(row("GPU retenida/pico (contabilidad backend)", format!("{} B / {} B", snap.gpu_memory_bytes, snap.gpu_memory_peak_bytes)));
                    }
                    None => {
                        column = column.child(wrapped_text_hint(
                            theme,
                            "Sin snapshot todavía: activa y reconstruye (el siguiente frame lo captura).",
                        ));
                    }
                }
                column.build()
            },
        ))
        .child(
            Text::new("Navega o toca un botón para reconstruir y refrescar estos valores.")
                .wrap(crate::TextWrap::Word),
        )
        .build()
}

fn wrapped_text_hint(theme: &MaterialTheme, text: &str) -> View {
    Text::new(text.to_string())
        .color(theme.colors.on_surface_variant)
        .wrap(crate::TextWrap::Word)
        .build()
}
