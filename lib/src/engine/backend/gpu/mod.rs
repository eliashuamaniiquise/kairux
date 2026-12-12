//! GPU (Vulkan) backend — Phase 05A scope: offscreen
//! rendering of the supported subset (`Clear` +
//! `FillRoundedRect` solid/gradient/rounded) through a real
//! Vulkan pipeline, with explicit readback into a CPU mirror
//! for `pixels()`/PPM. Everything else (text, paths, images,
//! layers, effects, transformed clips) is counted as
//! unsupported in the diagnostics instead of being silently
//! mis-rendered — full parity arrives in 05B–05D.
//!
//! Rendering itself happens on the GPU (SDF coverage +
//! gradient in the fragment shader, alpha blending in
//! hardware); the CPU only supplies transformed vertices —
//! the framebuffer is never rendered on CPU and uploaded.
//! Native presentation (swapchain) is a pending milestone:
//! this backend presents through the readback mirror until
//! then, which diagnostics state explicitly.

#![allow(dead_code)]

mod glyph_atlas;
mod path_mask_cache;
mod texture_cache;
pub(super) mod vulkan;

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::Color;
use crate::core::{ColorA, Paint, Point, Premultiplied, Rect};
use crate::typography::{FontManager, FontManagerError, GammaMode, Glyph, LayoutConfig, TextWrap};

use self::path_mask_cache::{MaskKey, PathMaskCache};
use self::texture_cache::{GpuTexture, TextureCache, TextureKey};
use self::vulkan::commands::CommandResources;
use self::vulkan::ffi::*;
use self::vulkan::instance::VulkanContext;
use self::vulkan::loader::{GpuError, GpuResult, check};
use self::vulkan::memory::{GpuBuffer, GpuImage};
use self::vulkan::pipeline::{
    GpuImagePipeline, GpuPipeline, GpuRenderPasses, StencilMode, create_framebuffer,
};
use super::super::commands::DrawCommand;
use super::super::frame::GpuInfo;
use super::super::painter::RoundedRect;
use super::super::surface::scaled_coord;
use super::super::surface::{Clip, Surface};
use super::RenderBackend;

/// Initial vertex buffer capacity (bytes); grows on demand
/// between frames (previous submission already waited).
const INITIAL_VERTEX_BYTES: usize = 1024 * 1024;
/// Bytes per rect vertex (66 floats, layout in pipeline.rs).
const RECT_VERTEX_BYTES: usize = 264;
const RECT_VERTEX_FLOATS: usize = 66;

#[derive(Default)]
struct GpuStats {
    draw_calls: usize,
    memory_bytes: usize,
    unsupported: Vec<(&'static str, u64)>,
    unsupported_count: u64,
    submit_duration: Duration,
    prep_duration: Duration,
    record_duration: Duration,
    fence_wait_duration: Duration,
    readback_duration: Duration,
    gpu_time_ns: u64,
    readbacks: u64,
    transfer_bytes: u64,
    present_duration: Duration,
    skipped_frames: u64,
    text_draw_calls: usize,
    glyph_errors: u64,
    text_segment_copies: u64,
    vector_triangles: usize,
    tessellation_duration: Duration,
    batches: usize,
    errors: u64,
    last_error: String,
}

impl GpuStats {
    fn note_unsupported(&mut self, op: &'static str) {
        self.unsupported_count += 1;
        if let Some((_, count)) = self.unsupported.iter_mut().find(|(name, _)| *name == op) {
            *count += 1;
        } else {
            self.unsupported.push((op, 1));
        }
    }

    fn note_error(&mut self, error: &GpuError) {
        self.errors += 1;
        self.last_error = error.to_string();
    }

    fn unsupported_summary(&self) -> String {
        self.unsupported
            .iter()
            .map(|(name, count)| format!("{name}×{count}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Offscreen Vulkan backend. Declared with `ctx` last so
/// drop order is: resources first, context (device +
/// instance) last — plus an explicit idle-wait in Drop.
pub(crate) struct GpuBackend {
    pipeline: GpuPipeline,
    color_image: Option<GpuImage>,
    depth_image: Option<GpuImage>,
    /// Text-segment scratch (pre-segment copy of the
    /// target, read as input attachment while glyphs blend
    /// into the target). Layouts are tracked manually
    /// because segment copies happen between pass instances.
    scratch_off: Option<GpuImage>,
    scratch_off_layout: u32,
    scratch_present: Option<GpuImage>,
    scratch_present_layout: u32,
    scratch_present_format: u32,
    scratch_present_extent: (u32, u32),
    /// Per-swapchain-image text framebuffers
    /// [scratch, depth, target].
    present_text_fbs: Vec<VkFramebuffer>,
    framebuffers_off: [VkFramebuffer; 3],
    passes_off: GpuRenderPasses,
    passes_present: Option<GpuRenderPasses>,
    destroy_framebuffer: Option<self::vulkan::loader::PFN_vkDestroyFramebuffer>,
    vertex_buffer: Option<GpuBuffer>,
    index_buffer: Option<GpuBuffer>,
    readback_buffer: Option<GpuBuffer>,
    commands: CommandResources,
    query_pool: VkQueryPool,
    destroy_query_pool: Option<self::vulkan::loader::PFN_vkDestroyQueryPool>,
    logical: (usize, usize),
    physical: (usize, usize),
    density: f32,
    background: Color,
    mirror: Vec<Color>,
    clip_stack: Vec<Clip>,
    stats: GpuStats,
    last_raster_duration: Duration,
    vertices: Vec<f32>,
    indices: Vec<u32>,
    swapchain: Option<self::vulkan::swapchain::Swapchain>,
    present_pipeline: Option<GpuPipeline>,
    frame_slots: Vec<FrameSlot>,
    frame_index: usize,
    last_present_slot: usize,
    last_image_index: usize,
    pending_present: Option<(usize, usize)>,
    swapchain_dirty: bool,
    mirror_valid: bool,
    readback_enabled: bool,
    image_pipeline: Option<GpuImagePipeline>,
    image_stencil_pipeline: Option<GpuImagePipeline>,
    image_stencil_format: u32,
    rect_stencil_pipeline: Option<GpuPipeline>,
    rect_stencil_format: u32,
    clip_inc_pipeline: Option<GpuImagePipeline>,
    clip_dec_pipeline: Option<GpuImagePipeline>,
    clip_pipeline_format: u32,
    clip_vertex_buffer: Option<GpuBuffer>,
    clip_index_buffer: Option<GpuBuffer>,
    clip_vertices: Vec<f32>,
    clip_indices: Vec<u32>,
    vector_pipeline: Option<GpuImagePipeline>,
    vector_stencil_pipeline: Option<GpuImagePipeline>,
    vector_stencil_format: u32,
    vector_pipeline_format: u32,
    vector_vertex_buffer: Option<GpuBuffer>,
    vector_index_buffer: Option<GpuBuffer>,
    vector_vertices: Vec<f32>,
    vector_indices: Vec<u32>,
    mask_cache: PathMaskCache,
    text_pipeline: Option<GpuImagePipeline>,
    text_stencil_pipeline: Option<GpuImagePipeline>,
    text_stencil_format: u32,
    text_pipeline_format: u32,
    atlas: self::glyph_atlas::GlyphAtlas,
    atlas_available: bool,
    atlas_config: Option<String>,
    text_fb_sets: std::collections::HashMap<(usize, usize, bool), VkDescriptorSet>,
    text_gen_seen: u64,
    text_vertex_buffer: Option<GpuBuffer>,
    text_index_buffer: Option<GpuBuffer>,
    text_vertices: Vec<f32>,
    text_indices: Vec<u32>,
    image_pipeline_format: u32,
    sampler: VkSampler,
    descriptor_pool: VkDescriptorPool,
    texture_cache: TextureCache,
    image_vertex_buffer: Option<GpuBuffer>,
    image_index_buffer: Option<GpuBuffer>,
    image_vertices: Vec<f32>,
    image_indices: Vec<u32>,
    staging_scratch: Vec<u8>,
    frame_no: u64,
    ctx: VulkanContext,
}

impl GpuBackend {
    pub(crate) fn new(
        logical_width: usize,
        logical_height: usize,
        background: Color,
        density: f32,
    ) -> GpuResult<Self> {
        let ctx = VulkanContext::create()?;
        let passes_off = GpuRenderPasses::create(
            &ctx,
            VK_FORMAT_R8G8B8A8_UNORM,
            VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        )?;
        let pipeline = GpuPipeline::create(&ctx, passes_off.clear, 0, StencilMode::Disabled)?;
        let rect_stencil_pipeline =
            GpuPipeline::create(&ctx, passes_off.clear, 0, StencilMode::TestAtLeastDepth)?;
        let physical = (
            crate::engine::surface::physical_dimension(logical_width, density)
                .unwrap_or(logical_width),
            crate::engine::surface::physical_dimension(logical_height, density)
                .unwrap_or(logical_height),
        );
        let commands = CommandResources::create(&ctx)?;
        let query_pool = create_query_pool(&ctx)?;
        let index_buffer = GpuBuffer::create(
            &ctx,
            64 * 1024,
            VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
        )?;
        let mut backend = Self {
            pipeline,
            rect_stencil_pipeline: Some(rect_stencil_pipeline),
            rect_stencil_format: VK_FORMAT_R8G8B8A8_UNORM,
            color_image: None,
            scratch_off: None,
            scratch_off_layout: VK_IMAGE_LAYOUT_UNDEFINED,
            scratch_present: None,
            scratch_present_layout: VK_IMAGE_LAYOUT_UNDEFINED,
            scratch_present_format: 0,
            scratch_present_extent: (0, 0),
            present_text_fbs: Vec::new(),
            framebuffers_off: [VK_NULL_HANDLE; 3],
            depth_image: None,
            passes_off,
            passes_present: None,
            destroy_framebuffer: ctx.lib.destroy_framebuffer,
            vertex_buffer: None,
            index_buffer: Some(index_buffer),
            readback_buffer: None,
            commands,
            query_pool,
            destroy_query_pool: ctx.lib.destroy_query_pool,
            logical: (logical_width, logical_height),
            physical,
            density,
            background,
            mirror: Vec::new(),
            clip_stack: Vec::new(),
            stats: GpuStats::default(),
            last_raster_duration: Duration::ZERO,
            vertices: Vec::new(),
            indices: Vec::new(),
            swapchain: None,
            present_pipeline: None,
            frame_slots: Vec::new(),
            frame_index: 0,
            last_present_slot: 0,
            last_image_index: 0,
            pending_present: None,
            swapchain_dirty: false,
            mirror_valid: true,
            readback_enabled: true,
            image_pipeline: None,
            image_stencil_pipeline: None,
            image_stencil_format: 0,
            clip_inc_pipeline: None,
            clip_dec_pipeline: None,
            clip_pipeline_format: 0,
            clip_vertex_buffer: None,
            clip_index_buffer: None,
            clip_vertices: Vec::new(),
            clip_indices: Vec::new(),
            vector_pipeline: None,
            vector_stencil_pipeline: None,
            vector_stencil_format: 0,
            vector_pipeline_format: 0,
            vector_vertex_buffer: None,
            vector_index_buffer: None,
            vector_vertices: Vec::new(),
            vector_indices: Vec::new(),
            mask_cache: PathMaskCache::new(),
            text_pipeline: None,
            text_stencil_pipeline: None,
            text_stencil_format: 0,
            text_pipeline_format: 0,
            atlas: self::glyph_atlas::GlyphAtlas::new(1024),
            atlas_available: false,
            atlas_config: None,
            text_fb_sets: std::collections::HashMap::new(),
            text_gen_seen: 0,
            text_vertex_buffer: None,
            text_index_buffer: None,
            text_vertices: Vec::new(),
            text_indices: Vec::new(),
            image_pipeline_format: 0,
            sampler: VK_NULL_HANDLE,
            descriptor_pool: VK_NULL_HANDLE,
            texture_cache: TextureCache::new(),
            image_vertex_buffer: None,
            image_index_buffer: None,
            image_vertices: Vec::new(),
            image_indices: Vec::new(),
            staging_scratch: Vec::new(),
            frame_no: 0,
            ctx,
        };
        backend.create_target(physical)?;
        backend.init_image_resources()?;
        backend.ensure_vertex_capacity(INITIAL_VERTEX_BYTES)?;
        Ok(backend)
    }

    fn ensure_index_capacity(&mut self, needed_bytes: usize) -> GpuResult<()> {
        let current = self
            .index_buffer
            .as_ref()
            .map(|buffer| buffer.size as usize)
            .unwrap_or(0);
        if current >= needed_bytes {
            return Ok(());
        }
        self.index_buffer = None;
        let buffer = GpuBuffer::create(
            &self.ctx,
            needed_bytes.max(24) as VkDeviceSize,
            VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
        )?;
        self.index_buffer = Some(buffer);
        self.refresh_memory_stat();
        Ok(())
    }

    fn create_target(&mut self, physical: (usize, usize)) -> GpuResult<()> {
        self.free_all_text_fb_sets();
        self.destroy_offscreen_fbs();
        self.color_image = None;
        self.scratch_off = None;
        self.scratch_off_layout = VK_IMAGE_LAYOUT_UNDEFINED;
        self.depth_image = None;
        self.readback_buffer = None;
        let (width, height) = physical;
        let count = width
            .checked_mul(height)
            .ok_or_else(|| GpuError::Unsupported("framebuffer too large".into()))?;
        if count == 0 {
            self.physical = physical;
            self.mirror = Vec::new();
            return Ok(());
        }
        let image = GpuImage::create_color_target(&self.ctx, width as u32, height as u32)?;
        let scratch = GpuImage::create_color_scratch(
            &self.ctx,
            width as u32,
            height as u32,
            VK_FORMAT_R8G8B8A8_UNORM,
        )?;
        let depth = GpuImage::create_depth_target(&self.ctx, width as u32, height as u32)?;
        let mut fbs = [VK_NULL_HANDLE; 3];
        let mut created: Vec<VkFramebuffer> = Vec::new();
        let mut build = || -> GpuResult<()> {
            for (slot, rp) in [
                self.passes_off.clear,
                self.passes_off.load,
                self.passes_off.text,
            ]
            .iter()
            .enumerate()
            {
                // Text framebuffer: [scratch, depth, target].
                let attachments: &[VkImageView] = if slot == 2 {
                    &[scratch.view, depth.view, image.view]
                } else {
                    &[image.view, depth.view]
                };
                let fb =
                    create_framebuffer(&self.ctx, *rp, attachments, width as u32, height as u32)?;
                fbs[slot] = fb;
                created.push(fb);
            }
            Ok(())
        };
        if let Err(error) = build() {
            if let Some(destroy) = self.destroy_framebuffer {
                for fb in created {
                    // SAFETY: created by this backend above.
                    unsafe {
                        destroy(self.ctx.device, fb, std::ptr::null());
                    }
                }
            }
            return Err(error);
        }
        let readback = GpuBuffer::create(
            &self.ctx,
            (count * 4) as VkDeviceSize,
            VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            // HOST_CACHED matters: reading the copy back from
            // write-combining memory measured ~300 ms at
            // 1280x720 (05B.0 diagnosis); cached reads are
            // orders of magnitude faster for the mirror.
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT
                | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT
                | VK_MEMORY_PROPERTY_HOST_CACHED_BIT,
        )?;
        self.framebuffers_off = fbs;
        self.scratch_off = Some(scratch);
        self.scratch_off_layout = VK_IMAGE_LAYOUT_UNDEFINED;
        self.color_image = Some(image);
        self.depth_image = Some(depth);
        self.readback_buffer = Some(readback);
        self.physical = physical;
        self.mirror = vec![self.background; count];
        self.mirror_valid = true;
        self.refresh_memory_stat();
        Ok(())
    }

    fn destroy_offscreen_fbs(&mut self) {
        if let Some(destroy) = self.destroy_framebuffer {
            for fb in self.framebuffers_off {
                if !fb.is_null() {
                    // SAFETY: framebuffers created by this backend.
                    unsafe {
                        destroy(self.ctx.device, fb, std::ptr::null());
                    }
                }
            }
        }
        self.framebuffers_off = [VK_NULL_HANDLE; 3];
    }

    fn refresh_memory_stat(&mut self) {
        let mut bytes = 0usize;
        if let Some(image) = &self.color_image {
            bytes += image.bytes;
        }
        if let Some(depth) = &self.depth_image {
            bytes += depth.bytes;
        }
        if let Some(scratch) = &self.scratch_off {
            bytes += scratch.bytes;
        }
        if let Some(scratch) = &self.scratch_present {
            bytes += scratch.bytes;
        }
        for buffer in [
            &self.vertex_buffer,
            &self.index_buffer,
            &self.readback_buffer,
            &self.image_vertex_buffer,
            &self.image_index_buffer,
        ]
        .into_iter()
        .flatten()
        {
            bytes += buffer.size as usize;
        }
        bytes += self.texture_cache.bytes();
        self.stats.memory_bytes = bytes;
    }

    fn ensure_vertex_capacity(&mut self, needed_bytes: usize) -> GpuResult<()> {
        let current = self
            .vertex_buffer
            .as_ref()
            .map(|buffer| buffer.size as usize)
            .unwrap_or(0);
        if current >= needed_bytes {
            return Ok(());
        }
        // Caller guarantees the previous submission was
        // waited on (execute start), so replacing is safe.
        self.vertex_buffer = None;
        let buffer = GpuBuffer::create(
            &self.ctx,
            needed_bytes.max(8) as VkDeviceSize,
            VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
        )?;
        self.vertex_buffer = Some(buffer);
        self.refresh_memory_stat();
        Ok(())
    }

    fn effective_scissor(&self) -> VkRect2D {
        let mut logical = Clip {
            left: 0,
            top: 0,
            right: self.logical.0,
            bottom: self.logical.1,
        };
        for clip in &self.clip_stack {
            logical = Clip {
                left: logical.left.max(clip.left),
                top: logical.top.max(clip.top),
                right: logical.right.min(clip.right),
                bottom: logical.bottom.min(clip.bottom),
            };
        }
        let physical = logical
            .scaled_f32(self.density)
            .clamped(self.physical.0, self.physical.1);
        VkRect2D {
            offset: VkOffset2D {
                x: physical.left as i32,
                y: physical.top as i32,
            },
            extent: VkExtent2D {
                width: (physical.right - physical.left) as u32,
                height: (physical.bottom - physical.top) as u32,
            },
        }
    }

    fn unsupported(&mut self, op: &'static str) {
        self.stats.note_unsupported(op);
    }
}

impl Drop for GpuBackend {
    fn drop(&mut self) {
        // Idle the device before any field drops so pending
        // work never references destroyed resources. Fields
        // then drop in declaration order (ctx last).
        if !self.ctx.device.is_null()
            && let Some(wait_idle) = self.ctx.lib.device_wait_idle
        {
            // SAFETY: live device owned by ctx.
            unsafe {
                let _ = wait_idle(self.ctx.device);
            }
        }
        self.free_all_text_fb_sets();
        {
            let sets = self.mask_cache.drain_sets();
            if !sets.is_empty()
                && let Some(free_sets) = self.ctx.lib.free_descriptor_sets
            {
                // SAFETY: sets allocated from this pool;
                // device idled at drop start.
                unsafe {
                    free_sets(
                        self.ctx.device,
                        self.descriptor_pool,
                        sets.len() as u32,
                        sets.as_ptr(),
                    );
                }
            }
        }
        self.destroy_present_text_fbs();
        if !self.descriptor_pool.is_null() {
            if let Some(destroy) = self.ctx.lib.destroy_descriptor_pool {
                // SAFETY: pool created by new(); device idle.
                unsafe {
                    destroy(self.ctx.device, self.descriptor_pool, std::ptr::null());
                }
            }
            self.descriptor_pool = VK_NULL_HANDLE;
        }
        if !self.sampler.is_null() {
            if let Some(destroy) = self.ctx.lib.destroy_sampler {
                // SAFETY: sampler created by new(); device idle.
                unsafe {
                    destroy(self.ctx.device, self.sampler, std::ptr::null());
                }
            }
            self.sampler = VK_NULL_HANDLE;
        }
        if !self.query_pool.is_null() {
            if let Some(destroy) = self.destroy_query_pool {
                // SAFETY: pool created by new(); device idle.
                unsafe {
                    destroy(self.ctx.device, self.query_pool, std::ptr::null());
                }
            }
            self.query_pool = VK_NULL_HANDLE;
        }
    }
}

impl RenderBackend for GpuBackend {
    fn name(&self) -> &'static str {
        "gpu-vulkan"
    }

    fn begin_frame(&mut self) {
        self.clip_stack.clear();
        self.stats.draw_calls = 0;
        self.stats.text_draw_calls = 0;
        self.stats.vector_triangles = 0;
    }

    fn execute(
        &mut self,
        commands: &[DrawCommand<'_>],
        fonts: &mut FontManager,
    ) -> Result<(), FontManagerError> {
        let started = Instant::now();
        if let Err(error) = self.execute_inner(commands, fonts) {
            self.stats.note_error(&error);
        }
        self.last_raster_duration = started.elapsed();
        Ok(())
    }

    fn finish_frame(&mut self) {
        if self.swapchain.is_some() {
            self.present_pending();
            return;
        }
        if !self.readback_enabled {
            // Bench/diagnostics mode: skip the copy; the
            // mirror is stale until an explicit readback().
            self.mirror_valid = false;
            return;
        }
        if let Err(error) = self.readback() {
            self.stats.note_error(&error);
        }
    }

    fn last_raster_duration(&self) -> Duration {
        self.last_raster_duration
    }

    fn layer_stats(&self) -> super::super::composition::LayerStats {
        super::super::composition::LayerStats::default()
    }

    fn gpu_info(&self) -> GpuInfo {
        GpuInfo {
            available: true,
            device_name: self.ctx.info.name.clone(),
            device_type: self.ctx.info.type_name().to_string(),
            api_version: self.ctx.info.api_version_string(),
            draw_calls: self.stats.draw_calls,
            memory_bytes: self.stats.memory_bytes,
            unsupported_ops: self.stats.unsupported_summary(),
            unsupported_count: self.stats.unsupported_count,
            submit_duration: self.stats.submit_duration,
            prep_duration: self.stats.prep_duration,
            record_duration: self.stats.record_duration,
            fence_wait_duration: self.stats.fence_wait_duration,
            readback_duration: self.stats.readback_duration,
            gpu_time_ns: self.stats.gpu_time_ns,
            readbacks: self.stats.readbacks,
            transfer_bytes: self.stats.transfer_bytes,
            present_duration: self.stats.present_duration,
            present_mode: if self.swapchain.is_some() {
                "native".to_string()
            } else {
                "cpu-mirror".to_string()
            },
            swapchain_images: self.swapchain.as_ref().map_or(0, |sc| sc.images.len()),
            frames_in_flight: if self.swapchain.is_some() {
                self.frame_slots.len()
            } else {
                1
            },
            skipped_frames: self.stats.skipped_frames,
            atlas_pages: self.atlas.page_count(),
            atlas_glyphs: self.atlas.glyph_count(),
            atlas_hits: self.atlas.hits(),
            atlas_misses: self.atlas.misses(),
            atlas_uploads: self.atlas.uploads(),
            atlas_upload_bytes: self.atlas.upload_bytes(),
            atlas_evictions: self.atlas.evictions(),
            text_draw_calls: self.stats.text_draw_calls,
            path_masks: self.mask_cache.len(),
            mask_hits: self.mask_cache.hits(),
            mask_misses: self.mask_cache.misses(),
            vector_triangles: self.stats.vector_triangles,
            tessellation_duration: self.stats.tessellation_duration,
            textures: self.texture_cache.len(),
            texture_hits: self.texture_cache.hits(),
            texture_misses: self.texture_cache.misses(),
            batches: self.stats.batches,
            errors: self.stats.errors,
            last_error: self.stats.last_error.clone(),
        }
    }

    fn set_native_surface(&mut self, surface: &crate::NativeSurface) -> bool {
        self.attach_native(surface)
    }

    fn present_mode(&self) -> crate::PresentMode {
        if self.swapchain.is_some() {
            crate::PresentMode::Native
        } else {
            crate::PresentMode::CpuMirror
        }
    }

    fn readback(&mut self) {
        if let Err(error) = self.readback() {
            self.stats.note_error(&error);
        }
    }

    fn set_readback_enabled(&mut self, enabled: bool) {
        self.readback_enabled = enabled;
    }

    fn supports_scene(&self, commands: &[DrawCommand<'_>]) -> bool {
        self.unsupported_op(commands).is_none()
    }

    fn unsupported_op(&self, commands: &[DrawCommand<'_>]) -> Option<&'static str> {
        if !self.atlas_available
            && commands
                .iter()
                .any(|command| matches!(command, DrawCommand::DrawText { .. }))
        {
            return Some("DrawText");
        }
        scene_unsupported_op(commands, self.density)
    }

    fn resize_with_density(&mut self, width: usize, height: usize, density: f32) -> io::Result<()> {
        self.idle();
        self.logical = (width, height);
        self.density = density;
        let physical = (
            crate::engine::surface::physical_dimension(width, density).unwrap_or(width),
            crate::engine::surface::physical_dimension(height, density).unwrap_or(height),
        );
        self.create_target(physical).map_err(io::Error::from)?;
        if self.swapchain.is_some() {
            self.swapchain_dirty = true;
        }
        Ok(())
    }

    fn resize_physical_with_density(
        &mut self,
        physical_width: usize,
        physical_height: usize,
        density: f32,
    ) -> io::Result<()> {
        self.idle();
        self.density = density;
        self.logical = (
            crate::engine::surface::logical_dimension(physical_width, density)
                .unwrap_or(physical_width),
            crate::engine::surface::logical_dimension(physical_height, density)
                .unwrap_or(physical_height),
        );
        self.create_target((physical_width, physical_height))
            .map_err(io::Error::from)?;
        if self.swapchain.is_some() {
            self.swapchain_dirty = true;
        }
        Ok(())
    }

    fn dimensions(&self) -> (usize, usize) {
        self.logical
    }

    fn pixel_dimensions(&self) -> (usize, usize) {
        self.physical
    }

    fn density(&self) -> f32 {
        self.density
    }

    fn background_color(&self) -> Color {
        self.background
    }

    fn pixels(&self) -> Option<&[Color]> {
        if !self.mirror_valid {
            None
        } else {
            Some(&self.mirror)
        }
    }

    fn write_ppm(&self, output: &mut dyn Write) -> io::Result<()> {
        if !self.mirror_valid {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "GPU mirror is stale; call readback() first",
            ));
        }
        let (width, height) = self.physical;
        write!(output, "P6\n{width} {height}\n255\n")?;
        for color in &self.mirror {
            output.write_all(&[color.0, color.1, color.2])?;
        }
        output.flush()
    }

    fn write_terminal(&self, output: &mut dyn Write) -> io::Result<()> {
        let mut surface = Surface::new(
            self.physical.0.max(1),
            self.physical.1.max(1),
            self.background,
        )?;
        surface.pixels_mut().copy_from_slice(&self.mirror);
        surface.write_terminal(output)
    }
}

impl GpuBackend {
    /// Attaches an Xlib surface and builds the swapchain +
    /// frame slots. Returns false (keeping the mirror
    /// presentation path) when WSI is unavailable or any
    /// creation step fails — never a partial attach.
    fn attach_native(&mut self, surface: &crate::NativeSurface) -> bool {
        if self.swapchain.is_some() {
            return true;
        }
        let crate::NativeSurface::Xlib { display, window } = surface;
        if !self.ctx.surface_supported || !self.ctx.swapchain_supported {
            return false;
        }
        let query = match self::vulkan::swapchain::query_surface(&self.ctx, *display, *window) {
            Ok(query) => query,
            Err(_) => {
                return false;
            }
        };
        // Trust the surface capabilities: some drivers report
        // a fixed currentExtent before the window is viewable
        // (RADV/Xlib reported 954x1072 for a 320x200 window in
        // probes — verified against a C reference). Resize
        // our targets to the clamped extent; the host's
        // Resize dispatch later re-drives the physical size
        // to the real window size.
        let desired = (self.physical.0 as u32, self.physical.1 as u32);
        let extent = self::vulkan::swapchain::clamp_extent(
            desired,
            (
                query.caps.current_extent.width,
                query.caps.current_extent.height,
            ),
            (
                query.caps.min_image_extent.width,
                query.caps.min_image_extent.height,
            ),
            (
                query.caps.max_image_extent.width,
                query.caps.max_image_extent.height,
            ),
        );
        if extent != desired
            && self
                .create_target((extent.0 as usize, extent.1 as usize))
                .is_err()
        {
            if let Some(destroy) = self.ctx.lib.destroy_surface {
                unsafe {
                    destroy(self.ctx.instance, query.surface, std::ptr::null());
                }
            }
            return false;
        }
        let desired = (self.physical.0 as u32, self.physical.1 as u32);
        let format = query.format;
        let passes_present = match self::vulkan::pipeline::GpuRenderPasses::create(
            &self.ctx,
            format,
            VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
        ) {
            Ok(passes) => passes,
            Err(_) => {
                if let Some(destroy) = self.ctx.lib.destroy_surface {
                    unsafe {
                        destroy(self.ctx.instance, query.surface, std::ptr::null());
                    }
                }
                return false;
            }
        };
        let present_pipeline = if format != VK_FORMAT_R8G8B8A8_UNORM {
            match GpuPipeline::create(&self.ctx, passes_present.clear, 0, StencilMode::Disabled) {
                Ok(pipe) => Some(pipe),
                Err(_) => {
                    if let Some(destroy) = self.ctx.lib.destroy_surface {
                        unsafe {
                            destroy(self.ctx.instance, query.surface, std::ptr::null());
                        }
                    }
                    return false;
                }
            }
        } else {
            None
        };
        let render_pass = passes_present.clear;
        if self
            .ensure_image_pipeline_for_format(format, passes_present.clear)
            .is_err()
        {
            if let Some(destroy) = self.ctx.lib.destroy_surface {
                unsafe {
                    destroy(self.ctx.instance, query.surface, std::ptr::null());
                }
            }
            return false;
        }
        if self
            .ensure_text_pipeline_for_format(format, passes_present.text)
            .is_err()
        {
            if let Some(destroy) = self.ctx.lib.destroy_surface {
                unsafe {
                    destroy(self.ctx.instance, query.surface, std::ptr::null());
                }
            }
            return false;
        }
        if self
            .ensure_vector_pipeline_for_format(format, passes_present.clear)
            .is_err()
        {
            if let Some(destroy) = self.ctx.lib.destroy_surface {
                unsafe {
                    destroy(self.ctx.instance, query.surface, std::ptr::null());
                }
            }
            return false;
        }
        if self
            .ensure_stencil_pipelines_for_format(format, passes_present.clear, passes_present.text)
            .is_err()
        {
            if let Some(destroy) = self.ctx.lib.destroy_surface {
                unsafe {
                    destroy(self.ctx.instance, query.surface, std::ptr::null());
                }
            }
            return false;
        }
        let depth_view = self
            .depth_image
            .as_ref()
            .map(|depth| depth.view)
            .unwrap_or(VK_NULL_HANDLE);
        let swapchain = match self::vulkan::swapchain::Swapchain::create(
            &self.ctx,
            query,
            &passes_present,
            depth_view,
            None,
            desired,
        ) {
            Ok(sc) => sc,
            Err(_) => {
                return false;
            }
        };
        let mut slots = Vec::new();
        for _ in 0..2 {
            match make_frame_slot(&self.ctx) {
                Ok(slot) => slots.push(slot),
                Err(_) => return false,
            }
        }
        let _ = render_pass;
        self.present_pipeline = present_pipeline;
        self.passes_present = Some(passes_present);
        self.swapchain = Some(swapchain);
        if self.rebuild_present_text().is_err() {
            self.swapchain = None;
            self.passes_present = None;
            self.present_pipeline = None;
            self.scratch_present = None;
            return false;
        }
        self.frame_slots = slots;
        self.frame_index = 0;
        self.swapchain_dirty = false;
        self.mirror_valid = false;
        true
    }

    /// Presents the pending acquired image (finish_frame in
    /// native mode) and advances the frame slot rotation.
    fn present_pending(&mut self) {
        let Some((slot_idx, image_idx)) = self.pending_present.take() else {
            return;
        };
        // SAFETY: semaphore/slot/image from this frame's
        // execute_present; device alive until backend drop.
        unsafe {
            let started = Instant::now();
            let (swapchain_handle, render_sem) = {
                let sc = self.swapchain.as_ref().expect("present path");
                (sc.swapchain, sc.render_semaphores[image_idx])
            };
            let present_info = VkPresentInfoKHR {
                s_type: VK_STRUCTURE_TYPE_PRESENT_INFO_KHR,
                p_next: std::ptr::null(),
                wait_semaphore_count: 1,
                p_wait_semaphores: &render_sem,
                swapchain_count: 1,
                p_swapchains: &swapchain_handle,
                p_image_indices: &(image_idx as u32),
                p_results: std::ptr::null_mut(),
            };
            let present = match self
                .ctx
                .lib
                .dev(&self.ctx.lib.queue_present, "vkQueuePresentKHR")
            {
                Ok(f) => f,
                Err(error) => {
                    self.stats.note_error(&error);
                    return;
                }
            };
            let result = present(self.ctx.queue, &present_info);
            self.stats.present_duration = started.elapsed();
            match result {
                VK_SUCCESS => {}
                VK_SUBOPTIMAL_KHR_RESULT | VK_ERROR_OUT_OF_DATE_KHR_RESULT => {
                    self.swapchain_dirty = true;
                }
                other => {
                    self.stats
                        .note_error(&GpuError::Vk(other, "vkQueuePresentKHR"));
                    self.swapchain_dirty = true;
                }
            }
            self.last_present_slot = slot_idx;
            self.frame_index = (slot_idx + 1) % self.frame_slots.len().max(1);
            self.mirror_valid = false;
        }
    }

    fn init_image_resources(&mut self) -> GpuResult<()> {
        self.sampler = create_sampler(&self.ctx)?;
        self.descriptor_pool = create_descriptor_pool(&self.ctx)?;
        self.image_pipeline = Some(GpuImagePipeline::create(
            &self.ctx,
            self.passes_off.clear,
            StencilMode::Disabled,
        )?);
        self.image_pipeline_format = VK_FORMAT_R8G8B8A8_UNORM;
        self.image_stencil_pipeline = Some(GpuImagePipeline::create(
            &self.ctx,
            self.passes_off.clear,
            StencilMode::TestAtLeastDepth,
        )?);
        self.image_stencil_format = VK_FORMAT_R8G8B8A8_UNORM;
        self.vector_pipeline = Some(GpuImagePipeline::create_vector(
            &self.ctx,
            self.passes_off.clear,
            StencilMode::Disabled,
        )?);
        self.vector_pipeline_format = VK_FORMAT_R8G8B8A8_UNORM;
        self.vector_stencil_pipeline = Some(GpuImagePipeline::create_vector(
            &self.ctx,
            self.passes_off.clear,
            StencilMode::TestAtLeastDepth,
        )?);
        self.vector_stencil_format = VK_FORMAT_R8G8B8A8_UNORM;
        self.clip_inc_pipeline = Some(GpuImagePipeline::create_clip(
            &self.ctx,
            self.passes_off.clear,
            StencilMode::ClipIncrement,
        )?);
        self.clip_dec_pipeline = Some(GpuImagePipeline::create_clip(
            &self.ctx,
            self.passes_off.clear,
            StencilMode::ClipDecrement,
        )?);
        self.clip_pipeline_format = VK_FORMAT_R8G8B8A8_UNORM;
        // Atlas availability: R8_UNORM sampled support +
        // a sane page size for this device.
        let sampled = {
            let get_props = self.ctx.lib.dev(
                &self.ctx.lib.get_physical_device_format_properties,
                "vkGetPhysicalDeviceFormatProperties",
            )?;
            let mut props = VkFormatProperties::default();
            // SAFETY: props is a valid out-struct.
            unsafe {
                get_props(self.ctx.physical, VK_FORMAT_R8_UNORM, &mut props);
            }
            props.optimal_tiling_features & VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT != 0
        };
        let page_dim = page_dim_for_device(self.ctx.info.max_image_dimension_2d);
        self.atlas_available = sampled && page_dim >= 256;
        if self.atlas_available {
            self.atlas = self::glyph_atlas::GlyphAtlas::new(page_dim);
            self.text_pipeline = Some(GpuImagePipeline::create_text(
                &self.ctx,
                self.passes_off.text,
                StencilMode::Disabled,
            )?);
            self.text_pipeline_format = VK_FORMAT_R8G8B8A8_UNORM;
            self.text_stencil_pipeline = Some(GpuImagePipeline::create_text(
                &self.ctx,
                self.passes_off.text,
                StencilMode::TestAtLeastDepth,
            )?);
            self.text_stencil_format = VK_FORMAT_R8G8B8A8_UNORM;
        }
        Ok(())
    }

    /// (Re)creates the vector pipeline for a render-pass
    /// format (offscreen vs swapchain), idling first when
    /// replacing a live pipeline.
    fn ensure_vector_pipeline_for_format(
        &mut self,
        format: u32,
        render_pass_clear: VkRenderPass,
    ) -> GpuResult<()> {
        if self.vector_pipeline.is_some() && self.vector_pipeline_format == format {
            return Ok(());
        }
        if self.vector_pipeline.is_some() {
            self.idle();
            // Mask descriptor sets reference the old
            // pipeline's set layout: free and drop them.
            let sets = self.mask_cache.drain_sets();
            if !sets.is_empty()
                && let Some(free_sets) = self.ctx.lib.free_descriptor_sets
            {
                // SAFETY: sets allocated from this pool;
                // device idled above.
                unsafe {
                    free_sets(
                        self.ctx.device,
                        self.descriptor_pool,
                        sets.len() as u32,
                        sets.as_ptr(),
                    );
                }
            }
            self.refresh_memory_stat();
        }
        let pipe =
            GpuImagePipeline::create_vector(&self.ctx, render_pass_clear, StencilMode::Disabled)?;
        self.vector_pipeline = Some(pipe);
        self.vector_pipeline_format = format;
        Ok(())
    }

    /// Frees non-null descriptor sets from this pool.
    fn free_sets_filtered(&mut self, sets: &[VkDescriptorSet]) {
        let live: Vec<VkDescriptorSet> =
            sets.iter().copied().filter(|set| !set.is_null()).collect();
        if live.is_empty() {
            return;
        }
        if let Some(free_sets) = self.ctx.lib.free_descriptor_sets {
            // SAFETY: sets allocated from this pool; callers
            // idle the device before replacing layouts.
            unsafe {
                free_sets(
                    self.ctx.device,
                    self.descriptor_pool,
                    live.len() as u32,
                    live.as_ptr(),
                );
            }
        }
    }

    /// (Re)creates every stencil-variant pipeline for a
    /// render-pass format (rect/image/vector/text test
    /// variants plus the clip increment/decrement writers),
    /// flushing descriptor sets bound to replaced layouts.
    fn ensure_stencil_pipelines_for_format(
        &mut self,
        format: u32,
        rp_clear: VkRenderPass,
        rp_text: VkRenderPass,
    ) -> GpuResult<()> {
        let needs = self.rect_stencil_format != format
            || self.image_stencil_format != format
            || self.vector_stencil_format != format
            || self.clip_pipeline_format != format
            || (self.atlas_available && self.text_stencil_format != format)
            || self.rect_stencil_pipeline.is_none()
            || self.image_stencil_pipeline.is_none()
            || self.vector_stencil_pipeline.is_none()
            || self.clip_inc_pipeline.is_none()
            || self.clip_dec_pipeline.is_none()
            || (self.atlas_available && self.text_stencil_pipeline.is_none());
        if !needs {
            return Ok(());
        }
        self.idle();
        self.free_all_text_fb_sets();
        let mask_sets = self.mask_cache.drain_sets();
        self.free_sets_filtered(&mask_sets);
        let tex_sets = self.texture_cache.drain_sets();
        self.free_sets_filtered(&tex_sets);
        self.rect_stencil_pipeline = Some(GpuPipeline::create(
            &self.ctx,
            rp_clear,
            0,
            StencilMode::TestAtLeastDepth,
        )?);
        self.rect_stencil_format = format;
        self.image_stencil_pipeline = Some(GpuImagePipeline::create(
            &self.ctx,
            rp_clear,
            StencilMode::TestAtLeastDepth,
        )?);
        self.image_stencil_format = format;
        self.vector_stencil_pipeline = Some(GpuImagePipeline::create_vector(
            &self.ctx,
            rp_clear,
            StencilMode::TestAtLeastDepth,
        )?);
        self.vector_stencil_format = format;
        self.clip_inc_pipeline = Some(GpuImagePipeline::create_clip(
            &self.ctx,
            rp_clear,
            StencilMode::ClipIncrement,
        )?);
        self.clip_dec_pipeline = Some(GpuImagePipeline::create_clip(
            &self.ctx,
            rp_clear,
            StencilMode::ClipDecrement,
        )?);
        self.clip_pipeline_format = format;
        if self.atlas_available {
            self.text_stencil_pipeline = Some(GpuImagePipeline::create_text(
                &self.ctx,
                rp_text,
                StencilMode::TestAtLeastDepth,
            )?);
            self.text_stencil_format = format;
        }
        self.refresh_memory_stat();
        Ok(())
    }

    /// (Re)creates the text pipeline for a render-pass
    /// format (offscreen vs swapchain), idling first when
    /// replacing a live pipeline.
    fn ensure_text_pipeline_for_format(
        &mut self,
        format: u32,
        render_pass_text: VkRenderPass,
    ) -> GpuResult<()> {
        if !self.atlas_available {
            return Ok(());
        }
        if self.text_pipeline.is_some() && self.text_pipeline_format == format {
            return Ok(());
        }
        if self.text_pipeline.is_some() {
            self.idle();
            self.free_all_text_fb_sets();
        }
        let pipe =
            GpuImagePipeline::create_text(&self.ctx, render_pass_text, StencilMode::Disabled)?;
        self.text_pipeline = Some(pipe);
        self.text_pipeline_format = format;
        Ok(())
    }

    /// (Re)creates the image pipeline for a render-pass
    /// format (offscreen 37 vs swapchain format). Idles
    /// first when replacing a live pipeline.
    fn ensure_image_pipeline_for_format(
        &mut self,
        format: u32,
        render_pass: VkRenderPass,
    ) -> GpuResult<()> {
        if self.image_pipeline.is_some() && self.image_pipeline_format == format {
            return Ok(());
        }
        if self.image_pipeline.is_some() {
            self.idle();
            // Texture sets reference the replaced layout.
            let sets = self.texture_cache.drain_sets();
            self.free_sets_filtered(&sets);
            self.refresh_memory_stat();
        }
        let pipe = GpuImagePipeline::create(&self.ctx, render_pass, StencilMode::Disabled)?;
        self.image_pipeline = Some(pipe);
        self.image_pipeline_format = format;
        Ok(())
    }

    fn ensure_image_capacity(&mut self, verts_bytes: usize, indices_bytes: usize) -> GpuResult<()> {
        let cur_v = self
            .image_vertex_buffer
            .as_ref()
            .map_or(0, |b| b.size as usize);
        if cur_v < verts_bytes {
            self.image_vertex_buffer = None;
            self.image_vertex_buffer = Some(GpuBuffer::create(
                &self.ctx,
                verts_bytes.max(48) as VkDeviceSize,
                VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?);
        }
        let cur_i = self
            .image_index_buffer
            .as_ref()
            .map_or(0, |b| b.size as usize);
        if cur_i < indices_bytes {
            self.image_index_buffer = None;
            self.image_index_buffer = Some(GpuBuffer::create(
                &self.ctx,
                indices_bytes.max(24) as VkDeviceSize,
                VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?);
        }
        self.refresh_memory_stat();
        Ok(())
    }

    fn process_retired_textures(&mut self) {
        let ready = self.texture_cache.take_ready(self.frame_no);
        if ready.is_empty() {
            return;
        }
        if let Some(free_sets) = self.ctx.lib.free_descriptor_sets {
            for texture in &ready {
                // SAFETY: sets allocated from this pool; the
                // textures' last use is >= 3 frames old and
                // both frame slots have been waited since.
                unsafe {
                    free_sets(self.ctx.device, self.descriptor_pool, 1, &texture.set);
                    if !texture.set_stencil.is_null() {
                        free_sets(
                            self.ctx.device,
                            self.descriptor_pool,
                            1,
                            &texture.set_stencil,
                        );
                    }
                }
            }
        }
        // Textures drop here (images/views destroyed).
    }

    fn prepare_textures(&mut self, commands: &[DrawCommand<'_>]) -> GpuResult<()> {
        for command in commands {
            if let DrawCommand::DrawImage { image, .. } = command {
                let key = texture_key(image);
                if self.texture_cache.peek(&key) {
                    self.texture_cache.get_mut(&key, self.frame_no);
                } else {
                    self.upload_texture(image)?;
                }
            }
        }
        Ok(())
    }

    /// Allocates a combined-image-sampler descriptor set
    /// for one image view under the given set layout.
    fn alloc_sampler_set(
        &mut self,
        set_layout: VkDescriptorSetLayout,
        image_view: VkImageView,
    ) -> GpuResult<VkDescriptorSet> {
        let alloc_info = VkDescriptorSetAllocateInfo {
            s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
            p_next: std::ptr::null(),
            descriptor_pool: self.descriptor_pool,
            descriptor_set_count: 1,
            p_set_layouts: &set_layout,
        };
        let mut set: VkDescriptorSet = VK_NULL_HANDLE;
        let allocate = self.ctx.lib.dev(
            &self.ctx.lib.allocate_descriptor_sets,
            "vkAllocateDescriptorSets",
        )?;
        // SAFETY: pool/layout from this backend.
        unsafe {
            if let Err(error) = check(
                allocate(self.ctx.device, &alloc_info, &mut set),
                "vkAllocateDescriptorSets",
            ) {
                // Pool exhausted by deferred retirements:
                // idle (all frames done) and free retired
                // sets immediately, then retry once.
                self.idle();
                self.process_retired_forced();
                check(
                    allocate(self.ctx.device, &alloc_info, &mut set),
                    "vkAllocateDescriptorSets(retry)",
                )
                .map_err(|_| error)?;
            }
        }
        let image_info = VkDescriptorImageInfo {
            sampler: self.sampler,
            image_view,
            image_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        };
        let write = VkWriteDescriptorSet {
            s_type: VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
            p_next: std::ptr::null(),
            dst_set: set,
            dst_binding: 0,
            dst_array_element: 0,
            descriptor_count: 1,
            descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            p_image_info: &image_info,
            p_buffer_info: std::ptr::null(),
            p_texel_buffer_view: std::ptr::null(),
        };
        // SAFETY: set freshly allocated; write is complete.
        unsafe {
            self.ctx.lib.dev(
                &self.ctx.lib.update_descriptor_sets,
                "vkUpdateDescriptorSets",
            )?(self.ctx.device, 1, &write, 0, std::ptr::null());
        }
        Ok(set)
    }

    /// Uploads one static RGB image as a GPU texture
    /// (synchronous staging transfer; called only from the
    /// prepare phase after the previous frame's fence wait).
    fn upload_texture(&mut self, image: &crate::widgets::RgbImage) -> GpuResult<VkDescriptorSet> {
        let key = texture_key(image);
        if let Some(texture) = self.texture_cache.get_mut(&key, self.frame_no) {
            return Ok(texture.set);
        }
        let (width, height) = (image.width as u32, image.height as u32);
        let bytes = (width as usize) * (height as usize) * 4;
        self.texture_cache.retire_to_fit(bytes, &key, self.frame_no);
        self.process_retired_textures();

        // Expand RGB -> RGBA into the reusable scratch.
        self.staging_scratch.clear();
        self.staging_scratch.reserve(image.width * image.height * 4);
        for px in image.pixels.as_chunks::<3>().0 {
            self.staging_scratch
                .extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
        let mut staging = GpuBuffer::create(
            &self.ctx,
            self.staging_scratch.len() as VkDeviceSize,
            VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
        )?;
        {
            let mapped = staging.map(&self.ctx)?;
            // SAFETY: scratch length == staging buffer size.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.staging_scratch.as_ptr(),
                    mapped,
                    self.staging_scratch.len(),
                );
            }
            staging.unmap(&self.ctx);
        }
        let gpu_image = GpuImage::create_texture(&self.ctx, width, height)?;

        // Transfer submit on the offscreen command resources
        // (idle here: prepare runs after the fence wait).
        unsafe {
            self.commands.wait_previous(&self.ctx)?;
            self.commands.begin(&self.ctx)?;
            let cmd = self.commands.buffer;
            let lib = &self.ctx.lib;
            let range = VkImageSubresourceRange {
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            };
            let barrier_to_dst = VkImageMemoryBarrier {
                s_type: VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                p_next: std::ptr::null(),
                src_access_mask: 0,
                dst_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
                old_layout: VK_IMAGE_LAYOUT_UNDEFINED,
                new_layout: VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                image: gpu_image.image,
                subresource_range: range,
            };
            let barrier_fn = lib.dev(&lib.cmd_pipeline_barrier, "vkCmdPipelineBarrier")?;
            barrier_fn(
                cmd,
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &barrier_to_dst,
            );
            let copy = VkBufferImageCopy {
                buffer_offset: 0,
                buffer_row_length: 0,
                buffer_image_height: 0,
                image_subresource: VkImageSubresourceLayers {
                    aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                },
                image_offset: VkOffset3D { x: 0, y: 0, z: 0 },
                image_extent: VkExtent3D {
                    width,
                    height,
                    depth: 1,
                },
            };
            lib.dev(&lib.cmd_copy_buffer_to_image, "vkCmdCopyBufferToImage")?(
                cmd,
                staging.buffer,
                gpu_image.image,
                VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                1,
                &copy,
            );
            let barrier_to_read = VkImageMemoryBarrier {
                dst_access_mask: VK_ACCESS_SHADER_READ_BIT,
                old_layout: VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                new_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                ..barrier_to_dst
            };
            barrier_fn(
                cmd,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &barrier_to_read,
            );
            self.commands.submit(&self.ctx)?;
            self.commands.wait_previous(&self.ctx)?;
        }
        drop(staging);

        // Descriptor sets for the texture (plain + stencil
        // pipeline layouts).
        let set = {
            let layout = self
                .image_pipeline
                .as_ref()
                .expect("created in new")
                .set_layout;
            self.alloc_sampler_set(layout, gpu_image.view)?
        };
        let set_stencil = match self.image_stencil_pipeline.as_ref() {
            Some(pipe) => {
                let layout = pipe.set_layout;
                self.alloc_sampler_set(layout, gpu_image.view)?
            }
            None => VK_NULL_HANDLE,
        };
        self.texture_cache.insert(
            key,
            GpuTexture {
                image: gpu_image,
                set,
                set_stencil,
                bytes,
                last_used: self.frame_no,
            },
        );
        self.refresh_memory_stat();
        Ok(set)
    }

    /// Records one textured quad (cover UVs, rounded SDF clip
    /// in the image shader). Pipeline/descriptor binding is
    /// the caller's job (record_scene DrawImage arm).
    #[allow(clippy::too_many_arguments)]
    fn draw_image_quad(
        &mut self,
        cmd: VkCommandBuffer,
        image: crate::widgets::RgbImage,
        rect: RoundedRect,
        opacity: u8,
        set: VkDescriptorSet,
        layout: VkPipelineLayout,
    ) -> GpuResult<()> {
        // SAFETY: pass begun + image pipeline bound by caller;
        // descriptor set from the texture cache (prepared).
        unsafe {
            let lib = &self.ctx.lib;
            let logical = Rect::new(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
            );
            let (uv_min, uv_size) = cover_uv(
                logical.width,
                logical.height,
                image.width as f32,
                image.height as f32,
            );
            let base_vert = (self.image_vertices.len() / 12) as u32;
            let first_index = self.image_indices.len() as u32;
            let byte_offset = (self.image_vertices.len() * 4) as VkDeviceSize;
            let (x, y) = (logical.x, logical.y);
            let (x1, y1) = (logical.x + logical.width, logical.y + logical.height);
            let phys_w = self.physical.0.max(1) as f32;
            let phys_h = self.physical.1.max(1) as f32;
            let corners = [
                (x, y, 0.0f32, 0.0f32),
                (x1, y, 1.0, 0.0),
                (x1, y1, 1.0, 1.0),
                (x, y1, 0.0, 1.0),
            ];
            for (px, py, cu, cv) in corners {
                self.image_vertices.extend_from_slice(&[
                    px / phys_w * 2.0 - 1.0,
                    py / phys_h * 2.0 - 1.0,
                    px,
                    py,
                    logical.x,
                    logical.y,
                    logical.width,
                    logical.height,
                    rect.radius as f32,
                    uv_min[0] + cu * uv_size[0],
                    uv_min[1] + cv * uv_size[1],
                    f32::from(opacity) / 255.0,
                ]);
            }
            self.image_indices.extend_from_slice(&[
                base_vert,
                base_vert + 1,
                base_vert + 2,
                base_vert,
                base_vert + 2,
                base_vert + 3,
            ]);
            let scissor = self.effective_scissor();
            lib.dev(&lib.cmd_set_scissor, "vkCmdSetScissor")?(cmd, 0, 1, &scissor);
            let vertex_buffer = self
                .image_vertex_buffer
                .as_ref()
                .expect("capacity ensured")
                .buffer;
            lib.dev(&lib.cmd_bind_vertex_buffers, "vkCmdBindVertexBuffers")?(
                cmd,
                0,
                1,
                &vertex_buffer,
                &byte_offset,
            );
            let index_buffer = self
                .image_index_buffer
                .as_ref()
                .expect("capacity ensured")
                .buffer;
            lib.dev(&lib.cmd_bind_index_buffer, "vkCmdBindIndexBuffer")?(
                cmd,
                index_buffer,
                0,
                VK_INDEX_TYPE_UINT32,
            );
            lib.dev(&lib.cmd_bind_descriptor_sets, "vkCmdBindDescriptorSets")?(
                cmd,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                layout,
                0,
                1,
                &set,
                0,
                std::ptr::null(),
            );
            lib.dev(&lib.cmd_draw_indexed, "vkCmdDrawIndexed")?(cmd, 6, 1, first_index, 0, 0);
            self.stats.draw_calls += 1;
            Ok(())
        }
    }

    /// Prepares text runs for this frame: lays out every
    /// DrawText with the shared FontManager (same metrics,
    /// hinting, subpixel phases and gamma as the CPU
    /// painter), uploads missing glyph masks to the atlas
    /// in one batch, and returns per-command prepared runs
    /// aligned with `commands` (None = no text there).
    fn prepare_glyphs(
        &mut self,
        commands: &[DrawCommand<'_>],
        fonts: &mut FontManager,
    ) -> GpuResult<Vec<Option<PreparedRun>>> {
        let mut runs: Vec<Option<PreparedRun>> = (0..commands.len()).map(|_| None).collect();
        if !self.atlas_available {
            return Ok(runs);
        }
        // Raster-config snapshot: any change flushes the atlas
        // (masks may have been rasterized differently).
        let snap = format!("{:?}|{:?}", fonts.raster_config(), fonts.hinting_config());
        if self.atlas_config.as_deref() != Some(snap.as_str()) {
            self.atlas.flush_all(self.frame_no);
            self.atlas_config = Some(snap);
        }

        struct Tentative {
            key: self::glyph_atlas::GlyphKey,
            left: i32,
            top: i32,
            w: u32,
            h: u32,
        }
        let mut builders: Vec<Option<(Vec<Tentative>, Color)>> =
            (0..commands.len()).map(|_| None).collect();
        let mut pending: Vec<(self::glyph_atlas::GlyphKey, Glyph)> = Vec::new();
        let mut pending_keys: std::collections::HashSet<self::glyph_atlas::GlyphKey> =
            std::collections::HashSet::new();

        for (idx, command) in commands.iter().enumerate() {
            let DrawCommand::DrawText {
                x,
                y,
                value,
                color,
                family,
                style,
                wrap,
                align,
                max_width,
            } = command
            else {
                continue;
            };
            let mut cfg = LayoutConfig::new()
                .density(self.density)
                .wrap(*wrap)
                .align(*align);
            if *wrap != TextWrap::None
                && let Some(w) = max_width
                && *w > 0.0
            {
                cfg = cfg.max_width(*w);
            }
            let managed = fonts
                .layout(family, value, style, &cfg)
                .map_err(GpuError::Font)?;
            let origin_x = scaled_coord(*x, self.density);
            let origin_y = scaled_coord(*y, self.density);
            let clamp_i32 = |v: i128| v.clamp(i32::MIN as i128, i32::MAX as i128) as i32;
            let mut quads = Vec::new();
            for line in &managed.layout.lines {
                for positioned in &line.glyphs {
                    let glyph = fonts
                        .glyph_at(
                            managed.font_id,
                            positioned.id,
                            managed.layout.font_size,
                            positioned.position.offset,
                        )
                        .map_err(GpuError::Font)?;
                    let (w, h) = (glyph.width() as u32, glyph.height() as u32);
                    if w == 0 || h == 0 {
                        continue;
                    }
                    let key = (
                        managed.font_id.0,
                        positioned.id.0,
                        managed.layout.font_size.to_bits(),
                        positioned.position.offset.x_index(),
                        positioned.position.offset.y_index(),
                    );
                    let left = origin_x
                        + i128::from(positioned.position.x)
                        + i128::from(glyph.metrics().bearing_x);
                    let top = origin_y + i128::from(positioned.position.y)
                        - i128::from(glyph.metrics().bearing_y);
                    if self.atlas.peek(&key).is_none() && !pending_keys.contains(&key) {
                        // Count the miss (lookup returns None).
                        self.atlas.lookup(&key);
                        pending_keys.insert(key);
                        pending.push((key, glyph));
                    } else {
                        self.atlas.lookup(&key);
                    }
                    quads.push(Tentative {
                        key,
                        left: clamp_i32(left),
                        top: clamp_i32(top),
                        w,
                        h,
                    });
                }
            }
            builders[idx] = Some((quads, *color));
        }
        if !pending.is_empty() {
            self.upload_glyphs_batch(&pending)?;
        }
        if self.atlas.generation() != self.text_gen_seen {
            self.free_all_text_fb_sets();
            self.text_gen_seen = self.atlas.generation();
        }
        let dim = self.atlas.page_dim() as f32;
        let gamma_linear = fonts.gamma_mode() == GammaMode::Linear;
        let mut total_quads = 0usize;
        for (idx, builder) in builders.into_iter().enumerate() {
            if let Some((tentative, color)) = builder {
                let mut quads = Vec::new();
                for t in tentative {
                    if let Some(rect) = self.atlas.peek(&t.key) {
                        quads.push(PreparedGlyphQuad {
                            page: rect.page,
                            uv: [
                                rect.x as f32 / dim,
                                rect.y as f32 / dim,
                                (rect.x + rect.w) as f32 / dim,
                                (rect.y + rect.h) as f32 / dim,
                            ],
                            x: t.left,
                            y: t.top,
                            w: t.w,
                            h: t.h,
                        });
                    }
                }
                total_quads += quads.len();
                runs[idx] = Some(PreparedRun {
                    quads,
                    color,
                    gamma_linear,
                });
            }
        }
        self.ensure_text_capacity(total_quads * 4 * 32 + 32, total_quads * 24 + 24)?;
        Ok(runs)
    }

    /// Uploads all newly packed glyph masks in one staging
    /// submit (barriers per touched page around its copies).
    fn upload_glyphs_batch(
        &mut self,
        pending: &[(self::glyph_atlas::GlyphKey, Glyph)],
    ) -> GpuResult<()> {
        let mut placements: Vec<(usize, self::glyph_atlas::AtlasRect, usize)> = Vec::new();
        let mut touched: Vec<usize> = Vec::new();
        for (idx, (key, glyph)) in pending.iter().enumerate() {
            match self.atlas.pack(
                &self.ctx,
                *key,
                glyph.width() as u32,
                glyph.height() as u32,
                self.frame_no,
            ) {
                Ok(rect) => {
                    if rect.page == usize::MAX {
                        continue;
                    }
                    if !touched.contains(&rect.page) {
                        touched.push(rect.page);
                    }
                    placements.push((rect.page, rect, idx));
                }
                Err(_) => {
                    self.stats.glyph_errors += 1;
                }
            }
        }
        if placements.is_empty() {
            return Ok(());
        }
        // Concatenate masks in placement order.
        self.staging_scratch.clear();
        let mut offsets: Vec<u64> = Vec::with_capacity(placements.len());
        for &(_, _, idx) in &placements {
            offsets.push(self.staging_scratch.len() as u64);
            self.staging_scratch
                .extend_from_slice(pending[idx].1.coverage());
        }
        let mut staging = GpuBuffer::create(
            &self.ctx,
            self.staging_scratch.len().max(1) as VkDeviceSize,
            VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
        )?;
        {
            let mapped = staging.map(&self.ctx)?;
            // SAFETY: scratch length == staging buffer size.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.staging_scratch.as_ptr(),
                    mapped,
                    self.staging_scratch.len(),
                );
            }
            staging.unmap(&self.ctx);
        }
        // SAFETY: own command resources; pages' layouts are
        // tracked by the atlas; copies stay inside regions.
        unsafe {
            self.commands.wait_previous(&self.ctx)?;
            self.commands.begin(&self.ctx)?;
            let cmd = self.commands.buffer;
            let lib = &self.ctx.lib;
            let barrier_fn = lib.dev(&lib.cmd_pipeline_barrier, "vkCmdPipelineBarrier")?;
            for &page_idx in &touched {
                let page = self.atlas.page_image(page_idx).expect("packed page");
                let old_layout = match self.atlas.page_layout(page_idx) {
                    self::glyph_atlas::PageLayout::Undefined => VK_IMAGE_LAYOUT_UNDEFINED,
                    self::glyph_atlas::PageLayout::ShaderReadOnly => {
                        VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL
                    }
                };
                let range = VkImageSubresourceRange {
                    aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                };
                let barrier_to_dst = VkImageMemoryBarrier {
                    s_type: VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                    p_next: std::ptr::null(),
                    src_access_mask: if old_layout == VK_IMAGE_LAYOUT_UNDEFINED {
                        0
                    } else {
                        VK_ACCESS_SHADER_READ_BIT
                    },
                    dst_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
                    old_layout,
                    new_layout: VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                    src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                    dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                    image: page.image,
                    subresource_range: range,
                };
                barrier_fn(
                    cmd,
                    VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    1,
                    &barrier_to_dst,
                );
                for (placement_idx, &(placement_page, rect, _)) in placements.iter().enumerate() {
                    if placement_page != page_idx {
                        continue;
                    }
                    let glyph = &pending[placements[placement_idx].2].1;
                    let copy = VkBufferImageCopy {
                        buffer_offset: offsets[placement_idx],
                        buffer_row_length: glyph.width() as u32,
                        buffer_image_height: glyph.height() as u32,
                        image_subresource: VkImageSubresourceLayers {
                            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                            mip_level: 0,
                            base_array_layer: 0,
                            layer_count: 1,
                        },
                        image_offset: VkOffset3D {
                            x: rect.x as i32,
                            y: rect.y as i32,
                            z: 0,
                        },
                        image_extent: VkExtent3D {
                            width: rect.w,
                            height: rect.h,
                            depth: 1,
                        },
                    };
                    lib.dev(&lib.cmd_copy_buffer_to_image, "vkCmdCopyBufferToImage")?(
                        cmd,
                        staging.buffer,
                        page.image,
                        VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                        1,
                        &copy,
                    );
                }
                let barrier_to_read = VkImageMemoryBarrier {
                    dst_access_mask: VK_ACCESS_SHADER_READ_BIT,
                    old_layout: VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                    new_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                    ..barrier_to_dst
                };
                barrier_fn(
                    cmd,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    1,
                    &barrier_to_read,
                );
            }
            self.commands.submit(&self.ctx)?;
            self.commands.wait_previous(&self.ctx)?;
        }
        drop(staging);
        for &page_idx in &touched {
            self.atlas.mark_uploaded(page_idx);
        }
        let total_bytes: u64 = placements
            .iter()
            .map(|&(_, rect, _)| (rect.w as u64) * (rect.h as u64))
            .sum();
        self.atlas.note_upload(total_bytes);
        Ok(())
    }

    fn ensure_text_capacity(&mut self, verts_bytes: usize, indices_bytes: usize) -> GpuResult<()> {
        let cur_v = self
            .text_vertex_buffer
            .as_ref()
            .map_or(0, |b| b.size as usize);
        if cur_v < verts_bytes {
            self.text_vertex_buffer = None;
            self.text_vertex_buffer = Some(GpuBuffer::create(
                &self.ctx,
                verts_bytes.max(32) as VkDeviceSize,
                VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?);
        }
        let cur_i = self
            .text_index_buffer
            .as_ref()
            .map_or(0, |b| b.size as usize);
        if cur_i < indices_bytes {
            self.text_index_buffer = None;
            self.text_index_buffer = Some(GpuBuffer::create(
                &self.ctx,
                indices_bytes.max(24) as VkDeviceSize,
                VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?);
        }
        self.refresh_memory_stat();
        Ok(())
    }

    /// Descriptor set for (framebuffer view, atlas page):
    /// binding 0 = input attachment (the framebuffer color),
    /// binding 1 = atlas page sampler. Allocated lazily and
    /// freed whenever framebuffers/pages are destroyed.
    fn ensure_text_fb_set(
        &mut self,
        fb_view: VkImageView,
        page: usize,
        stencil_variant: bool,
    ) -> GpuResult<VkDescriptorSet> {
        let key = (fb_view as usize, page, stencil_variant);
        if let Some(set) = self.text_fb_sets.get(&key) {
            return Ok(*set);
        }
        let pipe = if stencil_variant {
            self.text_stencil_pipeline
                .as_ref()
                .expect("text stencil pipeline in new/attach")
        } else {
            self.text_pipeline
                .as_ref()
                .expect("text pipeline in new/attach")
        };
        let page_image = self.atlas.page_image(page).expect("prepared page");
        let mut set: VkDescriptorSet = VK_NULL_HANDLE;
        {
            let alloc_info = VkDescriptorSetAllocateInfo {
                s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
                p_next: std::ptr::null(),
                descriptor_pool: self.descriptor_pool,
                descriptor_set_count: 1,
                p_set_layouts: &pipe.set_layout,
            };
            let allocate = self.ctx.lib.dev(
                &self.ctx.lib.allocate_descriptor_sets,
                "vkAllocateDescriptorSets",
            )?;
            // SAFETY: pool/layout from this backend.
            unsafe {
                check(
                    allocate(self.ctx.device, &alloc_info, &mut set),
                    "vkAllocateDescriptorSets(text)",
                )?;
            }
        }
        let input_info = VkDescriptorImageInfo {
            sampler: VK_NULL_HANDLE,
            image_view: fb_view,
            image_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        };
        let atlas_info = VkDescriptorImageInfo {
            sampler: self.sampler,
            image_view: page_image.view,
            image_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        };
        let writes = [
            VkWriteDescriptorSet {
                s_type: VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
                p_next: std::ptr::null(),
                dst_set: set,
                dst_binding: 0,
                dst_array_element: 0,
                descriptor_count: 1,
                descriptor_type: VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT,
                p_image_info: &input_info,
                p_buffer_info: std::ptr::null(),
                p_texel_buffer_view: std::ptr::null(),
            },
            VkWriteDescriptorSet {
                s_type: VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET,
                p_next: std::ptr::null(),
                dst_set: set,
                dst_binding: 1,
                dst_array_element: 0,
                descriptor_count: 1,
                descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
                p_image_info: &atlas_info,
                p_buffer_info: std::ptr::null(),
                p_texel_buffer_view: std::ptr::null(),
            },
        ];
        // SAFETY: set freshly allocated; writes are complete.
        unsafe {
            self.ctx.lib.dev(
                &self.ctx.lib.update_descriptor_sets,
                "vkUpdateDescriptorSets",
            )?(
                self.ctx.device,
                writes.len() as u32,
                writes.as_ptr(),
                0,
                std::ptr::null(),
            );
        }
        self.text_fb_sets.insert(key, set);
        Ok(set)
    }

    fn free_all_text_fb_sets(&mut self) {
        if self.text_fb_sets.is_empty() {
            return;
        }
        let sets: Vec<VkDescriptorSet> = self.text_fb_sets.values().copied().collect();
        self.text_fb_sets.clear();
        if let Some(free_sets) = self.ctx.lib.free_descriptor_sets {
            // SAFETY: sets allocated from this pool; callers
            // invoke this only after idle (resize/recreate/
            // drop) or at generation changes in prepare.
            unsafe {
                free_sets(
                    self.ctx.device,
                    self.descriptor_pool,
                    sets.len() as u32,
                    sets.as_ptr(),
                );
            }
        }
    }

    /// Records one prepared text run (already in the text
    /// subpass): glyphs batched per atlas page, order kept.
    fn draw_text_run(
        &mut self,
        cmd: VkCommandBuffer,
        run: &PreparedRun,
        layout: VkPipelineLayout,
        fb_color_view: VkImageView,
        stencil_variant: bool,
    ) -> GpuResult<()> {
        // SAFETY: in text subpass with text pipeline bound;
        // descriptor sets from ensure_text_fb_set.
        unsafe {
            let phys_w = self.physical.0.max(1) as f32;
            let phys_h = self.physical.1.max(1) as f32;
            let color = [
                f32::from(run.color.0) / 255.0,
                f32::from(run.color.1) / 255.0,
                f32::from(run.color.2) / 255.0,
            ];
            let gamma = if run.gamma_linear { 1.0 } else { 0.0 };
            let mut cur_page: Option<usize> = None;
            let mut first_index = 0u32;
            let mut count = 0u32;
            for quad in &run.quads {
                if cur_page != Some(quad.page) {
                    if count > 0 {
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_draw_indexed, "vkCmdDrawIndexed")?(
                            cmd,
                            count,
                            1,
                            first_index,
                            0,
                            0,
                        );
                        self.stats.draw_calls += 1;
                        self.stats.text_draw_calls += 1;
                        count = 0;
                    }
                    let set = self.ensure_text_fb_set(fb_color_view, quad.page, stencil_variant)?;
                    self.ctx.lib.dev(
                        &self.ctx.lib.cmd_bind_descriptor_sets,
                        "vkCmdBindDescriptorSets",
                    )?(
                        cmd,
                        VK_PIPELINE_BIND_POINT_GRAPHICS,
                        layout,
                        0,
                        1,
                        &set,
                        0,
                        std::ptr::null(),
                    );
                    cur_page = Some(quad.page);
                    first_index = self.text_indices.len() as u32;
                }
                let base = (self.text_vertices.len() / 8) as u32;
                let (x, y) = (quad.x as f32, quad.y as f32);
                let (x1, y1) = (x + quad.w as f32, y + quad.h as f32);
                let corners = [
                    (x, y, quad.uv[0], quad.uv[1]),
                    (x1, y, quad.uv[2], quad.uv[1]),
                    (x1, y1, quad.uv[2], quad.uv[3]),
                    (x, y1, quad.uv[0], quad.uv[3]),
                ];
                for (px, py, u, v) in corners {
                    self.text_vertices.extend_from_slice(&[
                        px / phys_w * 2.0 - 1.0,
                        py / phys_h * 2.0 - 1.0,
                        u,
                        v,
                        color[0],
                        color[1],
                        color[2],
                        gamma,
                    ]);
                }
                self.text_indices.extend_from_slice(&[
                    base,
                    base + 1,
                    base + 2,
                    base,
                    base + 2,
                    base + 3,
                ]);
                count += 6;
            }
            if count > 0 {
                self.ctx
                    .lib
                    .dev(&self.ctx.lib.cmd_draw_indexed, "vkCmdDrawIndexed")?(
                    cmd,
                    count,
                    1,
                    first_index,
                    0,
                    0,
                );
                self.stats.draw_calls += 1;
                self.stats.text_draw_calls += 1;
            }
            Ok(())
        }
    }

    /// Single-image layout barrier (outside render passes).
    #[allow(clippy::too_many_arguments)]
    fn barrier_image(
        &self,
        cmd: VkCommandBuffer,
        image: VkImage,
        old_layout: u32,
        new_layout: u32,
        src_stage: VkFlags,
        dst_stage: VkFlags,
        src_access: VkFlags,
        dst_access: VkFlags,
    ) -> GpuResult<()> {
        // SAFETY: cmd recording; image ranges owned here.
        unsafe {
            let barrier = VkImageMemoryBarrier {
                s_type: VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                p_next: std::ptr::null(),
                src_access_mask: src_access,
                dst_access_mask: dst_access,
                old_layout,
                new_layout,
                src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                image,
                subresource_range: VkImageSubresourceRange {
                    aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                },
            };
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_pipeline_barrier, "vkCmdPipelineBarrier")?(
                cmd,
                src_stage,
                dst_stage,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &barrier,
            );
            Ok(())
        }
    }

    /// Full-extent image copy (text segment snapshot).
    fn copy_image(
        &self,
        cmd: VkCommandBuffer,
        src: VkImage,
        dst: VkImage,
        extent: (u32, u32),
    ) -> GpuResult<()> {
        // SAFETY: both images sized `extent`, in transfer layouts.
        unsafe {
            let layers = VkImageSubresourceLayers {
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            };
            let copy = VkImageCopy {
                src_subresource: layers,
                src_offset: VkOffset3D { x: 0, y: 0, z: 0 },
                dst_subresource: layers,
                dst_offset: VkOffset3D { x: 0, y: 0, z: 0 },
                extent: VkExtent3D {
                    width: extent.0,
                    height: extent.1,
                    depth: 1,
                },
            };
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_copy_image, "vkCmdCopyImage")?(
                cmd,
                src,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                dst,
                VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                1,
                &copy,
            );
            Ok(())
        }
    }

    /// Copies the current target into the text scratch and
    /// leaves both images in the text render pass's initial
    /// layouts ([scratch]=TRANSFER_SRC input snapshot,
    /// [target]=final layout color destination). Called
    /// between pass instances at each text segment start.
    fn prepare_text_segment(
        &mut self,
        cmd: VkCommandBuffer,
        present_image: Option<usize>,
    ) -> GpuResult<()> {
        let (target_image, target_final, scratch_image, scratch_layout) = match present_image {
            None => {
                let image = self
                    .scratch_off
                    .as_ref()
                    .map_or(VK_NULL_HANDLE, |scratch| scratch.image);
                (
                    self.color_image
                        .as_ref()
                        .map_or(VK_NULL_HANDLE, |img| img.image),
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    image,
                    self.scratch_off_layout,
                )
            }
            Some(image_index) => {
                let sc = self.swapchain.as_ref().expect("present path");
                let image = self
                    .scratch_present
                    .as_ref()
                    .map_or(VK_NULL_HANDLE, |scratch| scratch.image);
                (
                    sc.images[image_index],
                    VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
                    image,
                    self.scratch_present_layout,
                )
            }
        };
        if target_image.is_null() || scratch_image.is_null() {
            return Err(GpuError::Unsupported(
                "DrawText (text scratch unavailable)".into(),
            ));
        }
        let extent = (self.physical.0 as u32, self.physical.1 as u32);
        // Between pass instances; tracked layouts match
        // the actual image states (see segment flow).
        {
            if scratch_layout != VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL {
                self.barrier_image(
                    cmd,
                    scratch_image,
                    scratch_layout,
                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                    VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    0,
                    VK_ACCESS_TRANSFER_WRITE_BIT,
                )?;
            }
            if target_final != VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL {
                self.barrier_image(
                    cmd,
                    target_image,
                    target_final,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    0,
                    VK_ACCESS_TRANSFER_READ_BIT,
                )?;
            }
            self.copy_image(cmd, target_image, scratch_image, extent)?;
            self.stats.text_segment_copies += 1;
            self.barrier_image(
                cmd,
                scratch_image,
                VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                VK_ACCESS_TRANSFER_WRITE_BIT,
                VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
            )?;
            if target_final != VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL {
                self.barrier_image(
                    cmd,
                    target_image,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    target_final,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                    VK_ACCESS_TRANSFER_READ_BIT,
                    VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                )?;
            }
        }
        match present_image {
            None => self.scratch_off_layout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
            Some(_) => self.scratch_present_layout = VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
        }
        Ok(())
    }

    fn destroy_present_text_fbs(&mut self) {
        if let Some(destroy) = self.destroy_framebuffer {
            for fb in self.present_text_fbs.drain(..) {
                if !fb.is_null() {
                    // SAFETY: framebuffers created by this backend.
                    unsafe {
                        destroy(self.ctx.device, fb, std::ptr::null());
                    }
                }
            }
        } else {
            self.present_text_fbs.clear();
        }
    }

    /// (Re)creates the present-mode text scratch and its
    /// per-image text framebuffers for the current
    /// swapchain. Caller must have idled the device.
    fn rebuild_present_text(&mut self) -> GpuResult<()> {
        self.destroy_present_text_fbs();
        self.free_all_text_fb_sets();
        let (format, width, height, views) = {
            let sc = self.swapchain.as_ref().expect("present path");
            (
                sc.format,
                sc.extent.width,
                sc.extent.height,
                sc.views.clone(),
            )
        };
        let scratch = GpuImage::create_color_scratch(&self.ctx, width, height, format)?;
        let depth_view = self
            .depth_image
            .as_ref()
            .map(|depth| depth.view)
            .unwrap_or(VK_NULL_HANDLE);
        let rp_text = self.passes_present.as_ref().expect("present passes").text;
        let mut fbs: Vec<VkFramebuffer> = Vec::new();
        for view in &views {
            match create_framebuffer(
                &self.ctx,
                rp_text,
                &[scratch.view, depth_view, *view],
                width,
                height,
            ) {
                Ok(fb) => fbs.push(fb),
                Err(error) => {
                    if let Some(destroy) = self.destroy_framebuffer {
                        for fb in fbs {
                            // SAFETY: created above.
                            unsafe {
                                destroy(self.ctx.device, fb, std::ptr::null());
                            }
                        }
                    }
                    return Err(error);
                }
            }
        }
        self.scratch_present = Some(scratch);
        self.scratch_present_layout = VK_IMAGE_LAYOUT_UNDEFINED;
        self.scratch_present_format = format;
        self.scratch_present_extent = (width, height);
        self.present_text_fbs = fbs;
        self.refresh_memory_stat();
        Ok(())
    }

    fn idle(&mut self) {
        if !self.ctx.device.is_null()
            && let Some(wait_idle) = self.ctx.lib.device_wait_idle
        {
            // SAFETY: live device.
            unsafe {
                let _ = wait_idle(self.ctx.device);
            }
        }
    }

    fn execute_inner(
        &mut self,
        commands: &[DrawCommand<'_>],
        fonts: &mut FontManager,
    ) -> GpuResult<()> {
        if self.swapchain.is_some() {
            return self.execute_present(commands, fonts);
        }
        // Handles come from this backend's own context;
        // recording only happens between begin/submit with
        // the fence waited on beforehand; buffer growth
        // happens before recording (pre-scan).
        {
            let fence_started = Instant::now();
            self.commands.wait_previous(&self.ctx)?;
            self.stats.fence_wait_duration = fence_started.elapsed();
            let prep_started = Instant::now();
            let prepared = self.prepare_vertices(commands, fonts)?;
            self.stats.prep_duration = prep_started.elapsed();
            let record_started = Instant::now();
            self.commands.begin(&self.ctx)?;
            let cmd = self.commands.buffer;
            self.record_scene(commands, cmd, None, self.query_pool, Some(&prepared))?;
            self.upload_vertices()?;
            self.stats.record_duration = record_started.elapsed();
            let submit_started = Instant::now();
            self.commands.submit(&self.ctx)?;
            self.stats.submit_duration = submit_started.elapsed();
            Ok(())
        }
    }

    /// Pre-scans the scene for the vertex upper bound and
    /// ensures the persistent vertex buffer can hold it.
    /// Frees every retired mask/texture set immediately.
    /// Caller must have idled the device (pool-exhaustion
    /// retry path in alloc_sampler_set).
    fn process_retired_forced(&mut self) {
        let masks = self.mask_cache.take_all_retired();
        let mut sets: Vec<VkDescriptorSet> = Vec::new();
        for mask in &masks {
            sets.push(mask.set);
            sets.push(mask.set_stencil);
        }
        self.free_sets_filtered(&sets);
        drop(masks);
        let textures = self.texture_cache.take_all_retired();
        let mut sets: Vec<VkDescriptorSet> = Vec::new();
        for texture in &textures {
            sets.push(texture.set);
            sets.push(texture.set_stencil);
        }
        self.free_sets_filtered(&sets);
    }

    fn process_retired_masks(&mut self) {
        let ready = self.mask_cache.take_ready(self.frame_no);
        if ready.is_empty() {
            return;
        }
        if let Some(free_sets) = self.ctx.lib.free_descriptor_sets {
            for mask in &ready {
                // SAFETY: sets allocated from this pool; the
                // masks' last use is >= 3 frames old and both
                // frame slots have been waited since.
                unsafe {
                    free_sets(self.ctx.device, self.descriptor_pool, 1, &mask.set);
                    if !mask.set_stencil.is_null() {
                        free_sets(self.ctx.device, self.descriptor_pool, 1, &mask.set_stencil);
                    }
                }
            }
        }
        // Masks drop here (images/views destroyed).
    }

    /// Prepares coverage masks for every non-rect vector
    /// path: cache hits reuse uploads; misses rasterize on
    /// the CPU with the shared rasterizer and upload in one
    /// staging batch. Rect paths keep the fast rect path at
    /// record time and are skipped here.
    fn prepare_paths(
        &mut self,
        commands: &[DrawCommand<'_>],
    ) -> GpuResult<Vec<Option<PreparedPath>>> {
        let mut out: Vec<Option<PreparedPath>> = (0..commands.len()).map(|_| None).collect();
        self.process_retired_masks();
        struct Pending {
            key: MaskKey,
            indices: Vec<usize>,
        }
        let mut pending: Vec<Pending> = Vec::new();
        let mut pending_pos: std::collections::HashMap<MaskKey, usize> =
            std::collections::HashMap::new();
        for (idx, command) in commands.iter().enumerate() {
            let DrawCommand::DrawPath {
                path,
                transform,
                paint,
            } = command
            else {
                continue;
            };
            let rect_fast = paint.style == crate::core::PaintStyle::Fill
                && paint.blend_mode == crate::core::BlendMode::SourceOver
                && path_rect_logical(path, *transform, self.density).is_some()
                && pack_gradient(paint, *transform).is_some();
            if rect_fast
                || !paint.is_finite()
                || !path.is_finite()
                || paint.blend_mode != crate::core::BlendMode::SourceOver
                || pack_gradient(paint, *transform).is_none()
            {
                continue;
            }
            let key = self::path_mask_cache::mask_key(
                path,
                *transform,
                paint,
                self.density,
                self.physical,
            );
            if let Some(mask) = self.mask_cache.get_mut(&key, self.frame_no) {
                out[idx] = Some(PreparedPath {
                    set: mask.set,
                    set_stencil: mask.set_stencil,
                    x: mask.x,
                    y: mask.y,
                    w: mask.width,
                    h: mask.height,
                });
            } else if let Some(&pos) = pending_pos.get(&key) {
                pending[pos].indices.push(idx);
            } else {
                pending_pos.insert(key.clone(), pending.len());
                pending.push(Pending {
                    key,
                    indices: vec![idx],
                });
            }
        }
        if pending.is_empty() {
            return Ok(out);
        }
        // CPU rasterization (shared rasterizer semantics).
        struct ReadyMask {
            key: MaskKey,
            indices: Vec<usize>,
            x: u32,
            y: u32,
            w: u32,
            h: u32,
            bytes: Vec<u8>,
        }
        let tess_started = Instant::now();
        let mut ready: Vec<ReadyMask> = Vec::new();
        for item in pending {
            let first = item.indices[0];
            let DrawCommand::DrawPath {
                path,
                transform,
                paint,
            } = &commands[first]
            else {
                continue;
            };
            let (x, y, w, h, values) = super::super::raster::rasterize_path_mask(
                path,
                *transform,
                paint,
                self.density,
                self.physical,
            );
            let bytes: Vec<u8> = values
                .iter()
                .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
                .collect();
            ready.push(ReadyMask {
                key: item.key,
                indices: item.indices,
                x: x as u32,
                y: y as u32,
                w: w as u32,
                h: h as u32,
                bytes,
            });
        }
        self.stats.tessellation_duration += tess_started.elapsed();
        // Batch upload (one staging submit for all masks).
        let mut images: Vec<Option<GpuImage>> = Vec::with_capacity(ready.len());
        let mut offsets: Vec<u64> = Vec::with_capacity(ready.len());
        self.staging_scratch.clear();
        for item in &ready {
            if item.w == 0 || item.h == 0 {
                images.push(None);
                offsets.push(0);
            } else {
                images.push(Some(GpuImage::create_atlas_page(
                    &self.ctx, item.w, item.h,
                )?));
                offsets.push(self.staging_scratch.len() as u64);
                self.staging_scratch.extend_from_slice(&item.bytes);
            }
        }
        if images.iter().any(Option::is_some) {
            let mut staging = GpuBuffer::create(
                &self.ctx,
                self.staging_scratch.len().max(1) as VkDeviceSize,
                VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?;
            {
                let mapped = staging.map(&self.ctx)?;
                // SAFETY: scratch length == staging buffer size.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.staging_scratch.as_ptr(),
                        mapped,
                        self.staging_scratch.len(),
                    );
                }
                staging.unmap(&self.ctx);
            }
            // SAFETY: own command resources, idle in prepare;
            // copies stay inside each mask's extent.
            unsafe {
                self.commands.wait_previous(&self.ctx)?;
                self.commands.begin(&self.ctx)?;
                let cmd = self.commands.buffer;
                let lib = &self.ctx.lib;
                let barrier_fn = lib.dev(&lib.cmd_pipeline_barrier, "vkCmdPipelineBarrier")?;
                for (slot, item) in ready.iter().enumerate() {
                    let Some(image) = &images[slot] else { continue };
                    let range = VkImageSubresourceRange {
                        aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    };
                    let barrier_to_dst = VkImageMemoryBarrier {
                        s_type: VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                        p_next: std::ptr::null(),
                        src_access_mask: 0,
                        dst_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
                        old_layout: VK_IMAGE_LAYOUT_UNDEFINED,
                        new_layout: VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                        src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                        dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                        image: image.image,
                        subresource_range: range,
                    };
                    barrier_fn(
                        cmd,
                        VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                        VK_PIPELINE_STAGE_TRANSFER_BIT,
                        0,
                        0,
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        1,
                        &barrier_to_dst,
                    );
                    let copy = VkBufferImageCopy {
                        buffer_offset: offsets[slot],
                        buffer_row_length: item.w,
                        buffer_image_height: item.h,
                        image_subresource: VkImageSubresourceLayers {
                            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                            mip_level: 0,
                            base_array_layer: 0,
                            layer_count: 1,
                        },
                        image_offset: VkOffset3D { x: 0, y: 0, z: 0 },
                        image_extent: VkExtent3D {
                            width: item.w,
                            height: item.h,
                            depth: 1,
                        },
                    };
                    lib.dev(&lib.cmd_copy_buffer_to_image, "vkCmdCopyBufferToImage")?(
                        cmd,
                        staging.buffer,
                        image.image,
                        VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                        1,
                        &copy,
                    );
                    let barrier_to_read = VkImageMemoryBarrier {
                        dst_access_mask: VK_ACCESS_SHADER_READ_BIT,
                        old_layout: VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                        new_layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                        ..barrier_to_dst
                    };
                    barrier_fn(
                        cmd,
                        VK_PIPELINE_STAGE_TRANSFER_BIT,
                        VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                        0,
                        0,
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        1,
                        &barrier_to_read,
                    );
                }
                self.commands.submit(&self.ctx)?;
                self.commands.wait_previous(&self.ctx)?;
            }
            drop(staging);
        }
        // Descriptor sets + cache insertion.
        for (item, image) in ready.into_iter().zip(images) {
            match image {
                None => {
                    let empty = PreparedPath {
                        set: VK_NULL_HANDLE,
                        set_stencil: VK_NULL_HANDLE,
                        x: item.x,
                        y: item.y,
                        w: 0,
                        h: 0,
                    };
                    for &idx in &item.indices {
                        out[idx] = Some(empty);
                    }
                }
                Some(image) => {
                    let bytes = (item.w as usize) * (item.h as usize);
                    self.mask_cache
                        .retire_to_fit(bytes, &item.key, self.frame_no);
                    self.process_retired_masks();
                    let set = {
                        let layout = self
                            .vector_pipeline
                            .as_ref()
                            .expect("created in new")
                            .set_layout;
                        self.alloc_sampler_set(layout, image.view)?
                    };
                    let set_stencil = match self.vector_stencil_pipeline.as_ref() {
                        Some(pipe) => {
                            let layout = pipe.set_layout;
                            self.alloc_sampler_set(layout, image.view)?
                        }
                        None => VK_NULL_HANDLE,
                    };
                    let prepared = PreparedPath {
                        set,
                        set_stencil,
                        x: item.x,
                        y: item.y,
                        w: item.w,
                        h: item.h,
                    };
                    self.mask_cache.insert(
                        item.key,
                        self::path_mask_cache::MaskTexture {
                            image,
                            set,
                            set_stencil,
                            bytes,
                            last_used: self.frame_no,
                            x: item.x,
                            y: item.y,
                            width: item.w,
                            height: item.h,
                        },
                    );
                    for &idx in &item.indices {
                        out[idx] = Some(prepared);
                    }
                }
            }
        }
        self.refresh_memory_stat();
        Ok(out)
    }

    fn ensure_vector_capacity(
        &mut self,
        verts_bytes: usize,
        indices_bytes: usize,
    ) -> GpuResult<()> {
        let cur_v = self
            .vector_vertex_buffer
            .as_ref()
            .map_or(0, |b| b.size as usize);
        if cur_v < verts_bytes {
            self.vector_vertex_buffer = None;
            self.vector_vertex_buffer = Some(GpuBuffer::create(
                &self.ctx,
                verts_bytes.max(224) as VkDeviceSize,
                VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?);
        }
        let cur_i = self
            .vector_index_buffer
            .as_ref()
            .map_or(0, |b| b.size as usize);
        if cur_i < indices_bytes {
            self.vector_index_buffer = None;
            self.vector_index_buffer = Some(GpuBuffer::create(
                &self.ctx,
                indices_bytes.max(24) as VkDeviceSize,
                VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?);
        }
        self.refresh_memory_stat();
        Ok(())
    }

    fn prepare_vertices(
        &mut self,
        commands: &[DrawCommand<'_>],
        fonts: &mut FontManager,
    ) -> GpuResult<PreparedScene> {
        self.stats.batches = 0;
        self.stats.tessellation_duration = Duration::ZERO;
        self.frame_no += 1;
        self.process_retired_textures();
        let mut quads = 0usize;
        let mut image_quads = 0usize;
        let mut vector_quads = 0usize;
        let mut clip_quads = 0usize;
        for command in commands {
            match command {
                DrawCommand::Clear(_) | DrawCommand::FillRoundedRect { .. } => quads += 1,
                DrawCommand::DrawImage { .. } => image_quads += 1,
                DrawCommand::DrawPath {
                    path,
                    transform,
                    paint,
                } if paint.style == crate::core::PaintStyle::Fill
                    && path_rect_logical(path, *transform, self.density).is_some() =>
                {
                    quads += 1;
                }
                DrawCommand::DrawPath { .. } => vector_quads += 1,
                DrawCommand::PushTransformedClip { .. } => clip_quads += 1,
                _ => {}
            }
        }
        self.ensure_vertex_capacity(quads * 4 * RECT_VERTEX_BYTES + RECT_VERTEX_BYTES)?;
        self.ensure_index_capacity(quads * 24 + 24)?;
        self.ensure_image_capacity(image_quads * 4 * 48 + 48, image_quads * 24 + 24)?;
        self.ensure_vector_capacity(vector_quads * 4 * 224 + 224, vector_quads * 24 + 24)?;
        self.ensure_clip_capacity(clip_quads * 4 * 8 + 32, clip_quads * 24 + 24)?;
        self.vertices.clear();
        self.indices.clear();
        self.image_vertices.clear();
        self.image_indices.clear();
        self.text_vertices.clear();
        self.text_indices.clear();
        self.vector_vertices.clear();
        self.vector_indices.clear();
        self.clip_vertices.clear();
        self.clip_indices.clear();
        self.prepare_textures(commands)?;
        let text = self.prepare_glyphs(commands, fonts)?;
        let paths = self.prepare_paths(commands)?;
        Ok(PreparedScene { text, paths })
    }

    /// Records one scene into `cmd` (already begun) against
    /// the given render pass/framebuffer/pipeline: timestamp
    /// reset+start, lazy renderpass begin on first draw,
    /// the command loop, end pass, timestamp end. Shared by
    /// the offscreen and native-present paths.
    #[allow(clippy::too_many_arguments, unused_assignments)]
    fn record_scene(
        &mut self,
        commands: &[DrawCommand<'_>],
        cmd: VkCommandBuffer,
        present_image: Option<usize>,
        query_pool: VkQueryPool,
        prepared: Option<&PreparedScene>,
    ) -> GpuResult<()> {
        // SAFETY: cmd is in recording state (caller began it);
        // handles belong to this backend's context. Segment
        // state machine: A instances (subpass 0, clear first
        // then load) carry rects/images/vector; text runs
        // switch to the two-subpass text render pass (B) so
        // gamma-correct blending can read the destination —
        // order is strictly preserved across switches.
        unsafe {
            let (
                rp_clear,
                rp_load,
                rp_text,
                fb_clear,
                fb_load,
                fb_text,
                rect_pipeline,
                text_pipeline_handle,
                text_layout_h,
                input_view,
                vector_pipeline_handle,
                vector_layout_h,
                rect_stencil_h,
                image_stencil_h,
                image_stencil_layout,
                text_stencil_h,
                text_stencil_layout,
                vector_stencil_h,
                vector_stencil_layout,
                clip_inc_h,
                clip_dec_h,
            ) = match present_image {
                None => {
                    let (tp, tl) = self
                        .text_pipeline
                        .as_ref()
                        .map_or((VK_NULL_HANDLE, VK_NULL_HANDLE), |pipe| {
                            (pipe.pipeline, pipe.layout)
                        });
                    (
                        self.passes_off.clear,
                        self.passes_off.load,
                        self.passes_off.text,
                        self.framebuffers_off[0],
                        self.framebuffers_off[1],
                        self.framebuffers_off[2],
                        self.pipeline.pipeline,
                        tp,
                        tl,
                        self.scratch_off
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |img| img.view),
                        self.vector_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.vector_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                        self.rect_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.image_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.image_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                        self.text_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.text_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                        self.vector_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.vector_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                        self.clip_inc_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.clip_dec_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                    )
                }
                Some(image_index) => {
                    let passes = self.passes_present.as_ref().expect("present passes");
                    let sc = self.swapchain.as_ref().expect("present path");
                    let (tp, tl) = self
                        .text_pipeline
                        .as_ref()
                        .map_or((VK_NULL_HANDLE, VK_NULL_HANDLE), |pipe| {
                            (pipe.pipeline, pipe.layout)
                        });
                    (
                        passes.clear,
                        passes.load,
                        passes.text,
                        sc.framebuffers[image_index][0],
                        sc.framebuffers[image_index][1],
                        self.present_text_fbs
                            .get(image_index)
                            .copied()
                            .unwrap_or(VK_NULL_HANDLE),
                        self.present_pipeline_handle(),
                        tp,
                        tl,
                        self.scratch_present
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |img| img.view),
                        self.vector_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.vector_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                        self.rect_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.image_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.image_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                        self.text_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.text_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                        self.vector_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.vector_stencil_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                        self.clip_inc_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                        self.clip_dec_pipeline
                            .as_ref()
                            .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                    )
                }
            };
            if !query_pool.is_null() {
                self.ctx
                    .lib
                    .dev(&self.ctx.lib.cmd_reset_query_pool, "vkCmdResetQueryPool")?(
                    cmd, query_pool, 0, 2,
                );
                self.ctx
                    .lib
                    .dev(&self.ctx.lib.cmd_write_timestamp, "vkCmdWriteTimestamp")?(
                    cmd,
                    VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                    query_pool,
                    0,
                );
            }
            let mut clear_color = self.background;
            let mut started = false;
            let mut in_text = false;
            let mut first_instance = true;
            let mut image_bound = false;
            let mut vector_bound = false;
            // Transformed-clip (stencil) state for this
            // recording: nesting depth plus the entry stack
            // mirroring the backend axis clip stack.
            let mut clip_depth: u32 = 0;
            let mut clip_entries: Vec<ClipEntry> = Vec::new();
            let mut clip_bound = false;
            let mut rect_stencil_bound = false;

            macro_rules! begin_a {
                () => {
                    if !started && !in_text {
                        let (rp, fb) = if first_instance {
                            (rp_clear, fb_clear)
                        } else {
                            (rp_load, fb_load)
                        };
                        let clear_vals = [
                            VkClearValue {
                                color: VkClearColorValueF32 {
                                    float32: color_to_f32(clear_color),
                                },
                            },
                            VkClearValue {
                                color: VkClearColorValueF32 { float32: [0.0; 4] },
                            },
                        ];
                        let begin_info = VkRenderPassBeginInfo {
                            s_type: VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,
                            p_next: std::ptr::null(),
                            render_pass: rp,
                            framebuffer: fb,
                            render_area: VkRect2D {
                                offset: VkOffset2D { x: 0, y: 0 },
                                extent: VkExtent2D {
                                    width: self.physical.0 as u32,
                                    height: self.physical.1 as u32,
                                },
                            },
                            clear_value_count: if first_instance { 2 } else { 0 },
                            p_clear_values: if first_instance {
                                clear_vals.as_ptr()
                            } else {
                                std::ptr::null()
                            },
                        };
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_begin_render_pass, "vkCmdBeginRenderPass")?(
                            cmd,
                            &begin_info,
                            VK_SUBPASS_CONTENTS_INLINE,
                        );
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_bind_pipeline, "vkCmdBindPipeline")?(
                            cmd,
                            VK_PIPELINE_BIND_POINT_GRAPHICS,
                            if clip_depth > 0 {
                                rect_stencil_h
                            } else {
                                rect_pipeline
                            },
                        );
                        rect_stencil_bound = clip_depth > 0;
                        if clip_depth > 0 {
                            self.ctx.lib.dev(
                                &self.ctx.lib.cmd_set_stencil_reference,
                                "vkCmdSetStencilReference",
                            )?(cmd, VK_STENCIL_FACE_FRONT_AND_BACK_BIT, clip_depth);
                        }
                        let viewport = VkViewport {
                            x: 0.0,
                            y: 0.0,
                            width: self.physical.0 as f32,
                            height: self.physical.1 as f32,
                            min_depth: 0.0,
                            max_depth: 1.0,
                        };
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_set_viewport, "vkCmdSetViewport")?(
                            cmd, 0, 1, &viewport,
                        );
                        let index_buffer =
                            self.index_buffer.as_ref().expect("capacity ensured").buffer;
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_bind_index_buffer, "vkCmdBindIndexBuffer")?(
                            cmd,
                            index_buffer,
                            0,
                            VK_INDEX_TYPE_UINT32,
                        );
                        let vertex_buffer = self
                            .vertex_buffer
                            .as_ref()
                            .expect("capacity ensured")
                            .buffer;
                        let zero_offset: VkDeviceSize = 0;
                        self.ctx.lib.dev(
                            &self.ctx.lib.cmd_bind_vertex_buffers,
                            "vkCmdBindVertexBuffers",
                        )?(cmd, 0, 1, &vertex_buffer, &zero_offset);
                        started = true;
                        first_instance = false;
                        // Fresh A instance binds the rect
                        // pipeline; other pipelines unbind.
                        image_bound = false;
                        vector_bound = false;
                        clip_bound = false;
                    }
                };
            }
            macro_rules! end_pass {
                () => {{
                    self.ctx
                        .lib
                        .dev(&self.ctx.lib.cmd_end_render_pass, "vkCmdEndRenderPass")?(cmd);
                    started = false;
                    in_text = false;
                }};
            }
            // Rect batching state (flush on scissor change).
            let mut batch_scissor: Option<VkRect2D> = None;
            let mut batch_first: u32 = 0;
            let mut batch_count: u32 = 0;
            macro_rules! flush_batch {
                () => {
                    if batch_count > 0 {
                        let scissor = batch_scissor.expect("batch scissor");
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_set_scissor, "vkCmdSetScissor")?(
                            cmd, 0, 1, &scissor,
                        );
                        if rect_stencil_bound {
                            self.ctx.lib.dev(
                                &self.ctx.lib.cmd_set_stencil_reference,
                                "vkCmdSetStencilReference",
                            )?(cmd, VK_STENCIL_FACE_FRONT_AND_BACK_BIT, clip_depth);
                        }
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_draw_indexed, "vkCmdDrawIndexed")?(
                            cmd,
                            batch_count,
                            1,
                            batch_first,
                            0,
                            0,
                        );
                        self.stats.draw_calls += 1;
                        self.stats.batches += 1;
                        batch_count = 0;
                        batch_scissor = None;
                    }
                };
            }
            macro_rules! append_batched {
                ($rect:expr, $grad:expr, $radius:expr) => {{
                    begin_a!();
                    if image_bound || vector_bound || clip_bound {
                        flush_batch!();
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_bind_pipeline, "vkCmdBindPipeline")?(
                            cmd,
                            VK_PIPELINE_BIND_POINT_GRAPHICS,
                            if clip_depth > 0 {
                                rect_stencil_h
                            } else {
                                rect_pipeline
                            },
                        );
                        rect_stencil_bound = clip_depth > 0;
                        image_bound = false;
                        vector_bound = false;
                        clip_bound = false;
                        // Other pipelines (image/vector/clip)
                        // bound their own buffers; restore the
                        // rect buffers for the batched draws.
                        let index_buffer =
                            self.index_buffer.as_ref().expect("capacity ensured").buffer;
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_bind_index_buffer, "vkCmdBindIndexBuffer")?(
                            cmd,
                            index_buffer,
                            0,
                            VK_INDEX_TYPE_UINT32,
                        );
                        let vertex_buffer = self
                            .vertex_buffer
                            .as_ref()
                            .expect("capacity ensured")
                            .buffer;
                        let zero_offset: VkDeviceSize = 0;
                        self.ctx.lib.dev(
                            &self.ctx.lib.cmd_bind_vertex_buffers,
                            "vkCmdBindVertexBuffers",
                        )?(cmd, 0, 1, &vertex_buffer, &zero_offset);
                    }
                    let scissor = self.effective_scissor();
                    if batch_count > 0 && batch_scissor != Some(scissor) {
                        flush_batch!();
                    }
                    if batch_count == 0 {
                        batch_scissor = Some(scissor);
                        batch_first = self.indices.len() as u32;
                    }
                    self.append_rect($rect, &$grad, $radius);
                    batch_count += 6;
                }};
            }

            macro_rules! draw_clip_writer {
                ($pipe:expr, $first:expr) => {{
                    self.ctx
                        .lib
                        .dev(&self.ctx.lib.cmd_bind_pipeline, "vkCmdBindPipeline")?(
                        cmd,
                        VK_PIPELINE_BIND_POINT_GRAPHICS,
                        $pipe,
                    );
                    let vertex_buffer = self
                        .clip_vertex_buffer
                        .as_ref()
                        .expect("capacity ensured")
                        .buffer;
                    let zero_offset: VkDeviceSize = 0;
                    self.ctx.lib.dev(
                        &self.ctx.lib.cmd_bind_vertex_buffers,
                        "vkCmdBindVertexBuffers",
                    )?(cmd, 0, 1, &vertex_buffer, &zero_offset);
                    let index_buffer = self
                        .clip_index_buffer
                        .as_ref()
                        .expect("capacity ensured")
                        .buffer;
                    self.ctx
                        .lib
                        .dev(&self.ctx.lib.cmd_bind_index_buffer, "vkCmdBindIndexBuffer")?(
                        cmd,
                        index_buffer,
                        0,
                        VK_INDEX_TYPE_UINT32,
                    );
                    let full = VkRect2D {
                        offset: VkOffset2D { x: 0, y: 0 },
                        extent: VkExtent2D {
                            width: self.physical.0 as u32,
                            height: self.physical.1 as u32,
                        },
                    };
                    self.ctx
                        .lib
                        .dev(&self.ctx.lib.cmd_set_scissor, "vkCmdSetScissor")?(
                        cmd, 0, 1, &full
                    );
                    self.ctx
                        .lib
                        .dev(&self.ctx.lib.cmd_draw_indexed, "vkCmdDrawIndexed")?(
                        cmd, 6, 1, $first, 0, 0,
                    );
                }};
            }

            for (cmd_idx, command) in commands.iter().enumerate() {
                let was_text = in_text;
                if in_text && !matches!(command, DrawCommand::DrawText { .. }) {
                    end_pass!();
                }
                match command {
                    DrawCommand::Clear(color) => {
                        clear_color = *color;
                        if started || was_text {
                            append_batched!(
                                Rect::new(0.0, 0.0, self.logical.0 as f32, self.logical.1 as f32),
                                pack_vertical(*color, *color, 255),
                                0.0
                            );
                        }
                    }
                    DrawCommand::FillRoundedRect { rect, top, bottom } => {
                        let logical = Rect::new(
                            rect.x as f32,
                            rect.y as f32,
                            rect.width as f32,
                            rect.height as f32,
                        );
                        append_batched!(
                            logical,
                            pack_vertical(*top, *bottom, 255),
                            rect.radius as f32
                        );
                    }
                    DrawCommand::PushClip(clip) => {
                        self.clip_stack.push(*clip);
                        clip_entries.push(ClipEntry::Axis);
                    }
                    DrawCommand::PushTransformedClip { rect, transform } => {
                        flush_batch!();
                        begin_a!();
                        let bounds = transform.map_rect(*rect);
                        self.clip_stack.push(Clip {
                            left: bounds.x.floor().max(0.0) as usize,
                            top: bounds.y.floor().max(0.0) as usize,
                            right: bounds.right().ceil().max(0.0) as usize,
                            bottom: bounds.bottom().ceil().max(0.0) as usize,
                        });
                        if clip_inc_h.is_null() {
                            // No writer pipeline (creation
                            // failed earlier): degrade to the
                            // axis bounds above and say so.
                            self.unsupported("TransformedClip");
                            clip_entries.push(ClipEntry::Axis);
                        } else {
                            let density = if self.density > 0.0 {
                                self.density
                            } else {
                                1.0
                            };
                            let phys_w = self.physical.0.max(1) as f32;
                            let phys_h = self.physical.1.max(1) as f32;
                            let mut corners = [(0.0f32, 0.0f32); 4];
                            let raw = [
                                (rect.x, rect.y),
                                (rect.x + rect.width, rect.y),
                                (rect.x + rect.width, rect.y + rect.height),
                                (rect.x, rect.y + rect.height),
                            ];
                            for (i, (lx, ly)) in raw.iter().enumerate() {
                                let p = transform.map_point(Point::new(*lx, *ly));
                                corners[i] = (
                                    p.x * density / phys_w * 2.0 - 1.0,
                                    p.y * density / phys_h * 2.0 - 1.0,
                                );
                            }
                            let first = self.append_clip_quad(corners);
                            draw_clip_writer!(clip_inc_h, first);
                            clip_depth += 1;
                            clip_bound = true;
                            image_bound = false;
                            vector_bound = false;
                            clip_entries.push(ClipEntry::Transformed { first_index: first });
                        }
                    }
                    DrawCommand::PopClip => {
                        self.clip_stack.pop();
                        if let Some(ClipEntry::Transformed { first_index }) = clip_entries.pop() {
                            flush_batch!();
                            begin_a!();
                            if !clip_dec_h.is_null() {
                                draw_clip_writer!(clip_dec_h, first_index);
                            }
                            clip_depth = clip_depth.saturating_sub(1);
                            clip_bound = true;
                            image_bound = false;
                            vector_bound = false;
                        }
                    }
                    DrawCommand::DrawShadow { .. } => self.unsupported("DrawShadow"),
                    DrawCommand::DrawImage {
                        image,
                        rect,
                        opacity,
                    } => {
                        flush_batch!();
                        begin_a!();
                        let (image_pipeline_handle, image_layout) = if clip_depth > 0 {
                            (image_stencil_h, image_stencil_layout)
                        } else {
                            (
                                self.image_pipeline
                                    .as_ref()
                                    .map_or(VK_NULL_HANDLE, |pipe| pipe.pipeline),
                                self.image_pipeline
                                    .as_ref()
                                    .map_or(VK_NULL_HANDLE, |pipe| pipe.layout),
                            )
                        };
                        if !image_pipeline_handle.is_null() {
                            let key = texture_key(image);
                            match self.texture_cache.peek_sets(&key) {
                                Some((plain_set, stencil_set)) => {
                                    let set = if clip_depth > 0 {
                                        stencil_set
                                    } else {
                                        plain_set
                                    };
                                    if set.is_null() {
                                        self.unsupported("DrawImage");
                                    } else {
                                        if !image_bound || clip_bound {
                                            self.ctx.lib.dev(
                                                &self.ctx.lib.cmd_bind_pipeline,
                                                "vkCmdBindPipeline",
                                            )?(
                                                cmd,
                                                VK_PIPELINE_BIND_POINT_GRAPHICS,
                                                image_pipeline_handle,
                                            );
                                            if clip_depth > 0 {
                                                self.ctx.lib.dev(
                                                    &self.ctx.lib.cmd_set_stencil_reference,
                                                    "vkCmdSetStencilReference",
                                                )?(
                                                    cmd,
                                                    VK_STENCIL_FACE_FRONT_AND_BACK_BIT,
                                                    clip_depth,
                                                );
                                            }
                                            image_bound = true;
                                            vector_bound = false;
                                            clip_bound = false;
                                        }
                                        self.draw_image_quad(
                                            cmd,
                                            *image,
                                            *rect,
                                            *opacity,
                                            set,
                                            image_layout,
                                        )?;
                                    }
                                }
                                None => self.unsupported("DrawImage"),
                            }
                        } else {
                            self.unsupported("DrawImage");
                        }
                    }
                    DrawCommand::DrawText { .. } => {
                        flush_batch!();
                        let run = prepared
                            .and_then(|scene| scene.text.get(cmd_idx))
                            .and_then(|run| run.as_ref());
                        match run {
                            Some(run) if !text_pipeline_handle.is_null() && !fb_text.is_null() => {
                                if !in_text {
                                    if started {
                                        end_pass!();
                                    } else if first_instance {
                                        begin_a!();
                                        end_pass!();
                                    }
                                    // Snapshot the target into
                                    // the scratch (input
                                    // attachment source) before
                                    // blending into the target.
                                    self.prepare_text_segment(cmd, present_image)?;
                                    let begin_info = VkRenderPassBeginInfo {
                                        s_type: VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,
                                        p_next: std::ptr::null(),
                                        render_pass: rp_text,
                                        framebuffer: fb_text,
                                        render_area: VkRect2D {
                                            offset: VkOffset2D { x: 0, y: 0 },
                                            extent: VkExtent2D {
                                                width: self.physical.0 as u32,
                                                height: self.physical.1 as u32,
                                            },
                                        },
                                        clear_value_count: 0,
                                        p_clear_values: std::ptr::null(),
                                    };
                                    self.ctx.lib.dev(
                                        &self.ctx.lib.cmd_begin_render_pass,
                                        "vkCmdBeginRenderPass",
                                    )?(
                                        cmd, &begin_info, VK_SUBPASS_CONTENTS_INLINE
                                    );
                                    self.ctx
                                        .lib
                                        .dev(&self.ctx.lib.cmd_next_subpass, "vkCmdNextSubpass")?(
                                        cmd,
                                        VK_SUBPASS_CONTENTS_INLINE,
                                    );
                                    self.ctx.lib.dev(
                                        &self.ctx.lib.cmd_bind_pipeline,
                                        "vkCmdBindPipeline",
                                    )?(
                                        cmd,
                                        VK_PIPELINE_BIND_POINT_GRAPHICS,
                                        if clip_depth > 0 {
                                            text_stencil_h
                                        } else {
                                            text_pipeline_handle
                                        },
                                    );
                                    if clip_depth > 0 {
                                        self.ctx.lib.dev(
                                            &self.ctx.lib.cmd_set_stencil_reference,
                                            "vkCmdSetStencilReference",
                                        )?(
                                            cmd, VK_STENCIL_FACE_FRONT_AND_BACK_BIT, clip_depth
                                        );
                                    }
                                    let viewport = VkViewport {
                                        x: 0.0,
                                        y: 0.0,
                                        width: self.physical.0 as f32,
                                        height: self.physical.1 as f32,
                                        min_depth: 0.0,
                                        max_depth: 1.0,
                                    };
                                    self.ctx
                                        .lib
                                        .dev(&self.ctx.lib.cmd_set_viewport, "vkCmdSetViewport")?(
                                        cmd, 0, 1, &viewport,
                                    );
                                    let scissor = self.effective_scissor();
                                    self.ctx
                                        .lib
                                        .dev(&self.ctx.lib.cmd_set_scissor, "vkCmdSetScissor")?(
                                        cmd, 0, 1, &scissor,
                                    );
                                    let vertex_buffer = self
                                        .text_vertex_buffer
                                        .as_ref()
                                        .expect("capacity ensured")
                                        .buffer;
                                    let zero_offset: VkDeviceSize = 0;
                                    self.ctx.lib.dev(
                                        &self.ctx.lib.cmd_bind_vertex_buffers,
                                        "vkCmdBindVertexBuffers",
                                    )?(
                                        cmd, 0, 1, &vertex_buffer, &zero_offset
                                    );
                                    let index_buffer = self
                                        .text_index_buffer
                                        .as_ref()
                                        .expect("capacity ensured")
                                        .buffer;
                                    self.ctx.lib.dev(
                                        &self.ctx.lib.cmd_bind_index_buffer,
                                        "vkCmdBindIndexBuffer",
                                    )?(
                                        cmd, index_buffer, 0, VK_INDEX_TYPE_UINT32
                                    );
                                    in_text = true;
                                }
                                self.draw_text_run(
                                    cmd,
                                    run,
                                    if clip_depth > 0 {
                                        text_stencil_layout
                                    } else {
                                        text_layout_h
                                    },
                                    input_view,
                                    clip_depth > 0,
                                )?;
                            }
                            _ => self.unsupported("DrawText"),
                        }
                    }
                    DrawCommand::DrawPath {
                        path,
                        transform,
                        paint,
                    } => {
                        let rect_grad = if paint.style == crate::core::PaintStyle::Fill
                            && paint.blend_mode == crate::core::BlendMode::SourceOver
                        {
                            path_rect_logical(path, *transform, self.density).and_then(|rect| {
                                pack_gradient(paint, *transform).map(|grad| (rect, grad))
                            })
                        } else {
                            None
                        };
                        match rect_grad {
                            Some((rect, grad)) => {
                                append_batched!(rect, grad, 0.0);
                            }
                            None => {
                                let prepared_path = prepared
                                    .and_then(|scene| scene.paths.get(cmd_idx))
                                    .and_then(|path| path.as_ref());
                                let mut drawn = false;
                                if let Some(pp) = prepared_path
                                    && !vector_pipeline_handle.is_null()
                                {
                                    if pp.w == 0 || pp.h == 0 {
                                        // Prepared empty mask:
                                        // CPU draws nothing too.
                                        drawn = true;
                                    } else if let Some(grad) = pack_gradient(paint, *transform) {
                                        flush_batch!();
                                        begin_a!();
                                        if !vector_bound || clip_bound {
                                            self.ctx.lib.dev(
                                                &self.ctx.lib.cmd_bind_pipeline,
                                                "vkCmdBindPipeline",
                                            )?(
                                                cmd,
                                                VK_PIPELINE_BIND_POINT_GRAPHICS,
                                                if clip_depth > 0 {
                                                    vector_stencil_h
                                                } else {
                                                    vector_pipeline_handle
                                                },
                                            );
                                            if clip_depth > 0 {
                                                self.ctx.lib.dev(
                                                    &self.ctx.lib.cmd_set_stencil_reference,
                                                    "vkCmdSetStencilReference",
                                                )?(
                                                    cmd,
                                                    VK_STENCIL_FACE_FRONT_AND_BACK_BIT,
                                                    clip_depth,
                                                );
                                            }
                                            let vertex_buffer = self
                                                .vector_vertex_buffer
                                                .as_ref()
                                                .expect("capacity ensured")
                                                .buffer;
                                            let zero_offset: VkDeviceSize = 0;
                                            self.ctx.lib.dev(
                                                &self.ctx.lib.cmd_bind_vertex_buffers,
                                                "vkCmdBindVertexBuffers",
                                            )?(
                                                cmd, 0, 1, &vertex_buffer, &zero_offset
                                            );
                                            let index_buffer = self
                                                .vector_index_buffer
                                                .as_ref()
                                                .expect("capacity ensured")
                                                .buffer;
                                            self.ctx.lib.dev(
                                                &self.ctx.lib.cmd_bind_index_buffer,
                                                "vkCmdBindIndexBuffer",
                                            )?(
                                                cmd, index_buffer, 0, VK_INDEX_TYPE_UINT32
                                            );
                                            vector_bound = true;
                                            image_bound = false;
                                            clip_bound = false;
                                        }
                                        let chosen_set = if clip_depth > 0 {
                                            pp.set_stencil
                                        } else {
                                            pp.set
                                        };
                                        if chosen_set.is_null() {
                                            drawn = false;
                                        } else {
                                            self.ctx.lib.dev(
                                                &self.ctx.lib.cmd_bind_descriptor_sets,
                                                "vkCmdBindDescriptorSets",
                                            )?(
                                                cmd,
                                                VK_PIPELINE_BIND_POINT_GRAPHICS,
                                                if clip_depth > 0 {
                                                    vector_stencil_layout
                                                } else {
                                                    vector_layout_h
                                                },
                                                0,
                                                1,
                                                &chosen_set,
                                                0,
                                                std::ptr::null(),
                                            );
                                            let scissor = self.effective_scissor();
                                            self.ctx.lib.dev(
                                                &self.ctx.lib.cmd_set_scissor,
                                                "vkCmdSetScissor",
                                            )?(
                                                cmd, 0, 1, &scissor
                                            );
                                            let first_index = self.append_vector_quad(pp, &grad);
                                            self.ctx.lib.dev(
                                                &self.ctx.lib.cmd_draw_indexed,
                                                "vkCmdDrawIndexed",
                                            )?(
                                                cmd, 6, 1, first_index, 0, 0
                                            );
                                            self.stats.draw_calls += 1;
                                            self.stats.vector_triangles += 2;
                                            drawn = true;
                                        }
                                    }
                                }
                                if !drawn {
                                    self.unsupported("DrawPath");
                                }
                            }
                        }
                    }
                    DrawCommand::BeginLayer { .. } => self.unsupported("BeginLayer"),
                    DrawCommand::EndLayer => self.unsupported("EndLayer"),
                    DrawCommand::DrawBackdropBlur { .. } => self.unsupported("DrawBackdropBlur"),
                    DrawCommand::PushOpacityMask(_) => self.unsupported("PushOpacityMask"),
                    DrawCommand::PopOpacityMask => self.unsupported("PopOpacityMask"),
                }
            }
            flush_batch!();
            if in_text {
                end_pass!();
            } else {
                begin_a!();
                end_pass!();
            }
            if !query_pool.is_null() {
                self.ctx
                    .lib
                    .dev(&self.ctx.lib.cmd_write_timestamp, "vkCmdWriteTimestamp")?(
                    cmd,
                    VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
                    query_pool,
                    1,
                );
            }
            Ok(())
        }
    }

    /// Uploads the CPU-built vertex slice (host-coherent:
    /// map+copy is the whole transfer, no flush by design).
    fn upload_vertices(&mut self) -> GpuResult<()> {
        if !self.clip_vertices.is_empty() {
            if let Some(buffer) = self.clip_vertex_buffer.as_mut() {
                let mapped = buffer.map(&self.ctx)?;
                // SAFETY: mapped region sized by prescan.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.clip_vertices.as_ptr().cast::<u8>(),
                        mapped,
                        self.clip_vertices.len() * 4,
                    );
                }
                buffer.unmap(&self.ctx);
            }
            if let Some(buffer) = self.clip_index_buffer.as_mut() {
                let mapped = buffer.map(&self.ctx)?;
                // SAFETY: mapped region sized by prescan.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.clip_indices.as_ptr().cast::<u8>(),
                        mapped,
                        self.clip_indices.len() * 4,
                    );
                }
                buffer.unmap(&self.ctx);
            }
        }
        if !self.vector_vertices.is_empty() {
            if let Some(buffer) = self.vector_vertex_buffer.as_mut() {
                let mapped = buffer.map(&self.ctx)?;
                // SAFETY: mapped region sized by prescan.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.vector_vertices.as_ptr().cast::<u8>(),
                        mapped,
                        self.vector_vertices.len() * 4,
                    );
                }
                buffer.unmap(&self.ctx);
            }
            if let Some(buffer) = self.vector_index_buffer.as_mut() {
                let mapped = buffer.map(&self.ctx)?;
                // SAFETY: mapped region sized by prescan.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.vector_indices.as_ptr().cast::<u8>(),
                        mapped,
                        self.vector_indices.len() * 4,
                    );
                }
                buffer.unmap(&self.ctx);
            }
        }
        if !self.text_vertices.is_empty() {
            if let Some(buffer) = self.text_vertex_buffer.as_mut() {
                let mapped = buffer.map(&self.ctx)?;
                // SAFETY: mapped region sized by prescan.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.text_vertices.as_ptr().cast::<u8>(),
                        mapped,
                        self.text_vertices.len() * 4,
                    );
                }
                buffer.unmap(&self.ctx);
            }
            if let Some(buffer) = self.text_index_buffer.as_mut() {
                let mapped = buffer.map(&self.ctx)?;
                // SAFETY: mapped region sized by prescan.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.text_indices.as_ptr().cast::<u8>(),
                        mapped,
                        self.text_indices.len() * 4,
                    );
                }
                buffer.unmap(&self.ctx);
            }
        }
        if !self.image_vertices.is_empty() {
            if let Some(buffer) = self.image_vertex_buffer.as_mut() {
                let mapped = buffer.map(&self.ctx)?;
                // SAFETY: mapped region sized by prescan.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.image_vertices.as_ptr().cast::<u8>(),
                        mapped,
                        self.image_vertices.len() * 4,
                    );
                }
                buffer.unmap(&self.ctx);
            }
            if let Some(buffer) = self.image_index_buffer.as_mut() {
                let mapped = buffer.map(&self.ctx)?;
                // SAFETY: mapped region sized by prescan.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        self.image_indices.as_ptr().cast::<u8>(),
                        mapped,
                        self.image_indices.len() * 4,
                    );
                }
                buffer.unmap(&self.ctx);
            }
        }
        if self.vertices.is_empty() {
            return Ok(());
        }
        if !self.indices.is_empty() {
            let buffer = self.index_buffer.as_mut().expect("capacity ensured");
            let mapped = buffer.map(&self.ctx)?;
            // SAFETY: mapped region is `indices.len() * 4` bytes
            // and the source slice has exactly that length.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    self.indices.as_ptr().cast::<u8>(),
                    mapped,
                    self.indices.len() * 4,
                );
            }
            buffer.unmap(&self.ctx);
        }
        // SAFETY: buffer sized by prepare_vertices pre-scan.
        unsafe {
            let buffer = self.vertex_buffer.as_mut().expect("capacity ensured");
            let mapped = buffer.map(&self.ctx)?;
            std::ptr::copy_nonoverlapping(
                self.vertices.as_ptr().cast::<u8>(),
                mapped,
                self.vertices.len() * 4,
            );
            buffer.unmap(&self.ctx);
            Ok(())
        }
    }

    /// Native-present execution: wait slot fence, acquire a
    /// swapchain image, record into it, submit behind the
    /// acquire semaphore (presentation happens in
    /// finish_frame). Two frames in flight via slot rotation.
    fn execute_present(
        &mut self,
        commands: &[DrawCommand<'_>],
        fonts: &mut FontManager,
    ) -> GpuResult<()> {
        // SAFETY: same invariants as execute_inner, plus the
        // acquire/render semaphore pairing documented inline.
        unsafe {
            if self.swapchain_dirty {
                self.idle();
                self.recreate_swapchain()?;
            }
            let slot_idx = self.frame_index;
            let fence_started = Instant::now();
            self.frame_slots[slot_idx]
                .resources
                .wait_previous(&self.ctx)?;
            self.stats.fence_wait_duration = fence_started.elapsed();
            let slot_pool = self.frame_slots[slot_idx].query_pool;
            self.read_timestamps(slot_pool);

            let prep_started = Instant::now();
            let prepared = self.prepare_vertices(commands, fonts)?;
            self.stats.prep_duration = prep_started.elapsed();

            // Acquire (retry once after recreation).
            let mut image_index: u32 = 0;
            let acquire_sem = self.frame_slots[slot_idx].acquire_sem;
            let mut attempt = 0;
            loop {
                let swapchain_handle = self.swapchain.as_ref().expect("present path").swapchain;
                let acquire = self
                    .ctx
                    .lib
                    .dev(&self.ctx.lib.acquire_next_image, "vkAcquireNextImageKHR")?;
                let result = acquire(
                    self.ctx.device,
                    swapchain_handle,
                    1_000_000_000,
                    acquire_sem,
                    VK_NULL_HANDLE,
                    &mut image_index,
                );
                match result {
                    VK_SUCCESS => break,
                    VK_SUBOPTIMAL_KHR_RESULT => {
                        self.swapchain_dirty = true;
                        break;
                    }
                    VK_TIMEOUT_RESULT => {
                        self.stats.skipped_frames += 1;
                        return Ok(());
                    }
                    VK_ERROR_OUT_OF_DATE_KHR_RESULT if attempt == 0 => {
                        attempt += 1;
                        self.idle();
                        self.recreate_swapchain()?;
                        continue;
                    }
                    other => {
                        return Err(GpuError::Vk(other, "vkAcquireNextImageKHR"));
                    }
                }
            }

            let record_started = Instant::now();
            self.frame_slots[slot_idx].resources.begin(&self.ctx)?;
            let cmd = self.frame_slots[slot_idx].resources.buffer;
            let slot_pool = self.frame_slots[slot_idx].query_pool;
            self.record_scene(
                commands,
                cmd,
                Some(image_index as usize),
                slot_pool,
                Some(&prepared),
            )?;
            self.upload_vertices()?;
            self.stats.record_duration = record_started.elapsed();
            let signal_sem = self
                .swapchain
                .as_ref()
                .expect("present path")
                .render_semaphores[image_index as usize];
            let submit_started = Instant::now();
            self.frame_slots[slot_idx].resources.submit_with(
                &self.ctx,
                Some(acquire_sem),
                VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                Some(signal_sem),
            )?;
            self.stats.submit_duration = submit_started.elapsed();
            self.pending_present = Some((slot_idx, image_index as usize));
            self.last_image_index = image_index as usize;
            Ok(())
        }
    }

    fn recreate_swapchain(&mut self) -> GpuResult<()> {
        // Keep depth/offscreen targets matched to the extent
        // the driver will actually give us.
        if let Some(sc) = self.swapchain.as_ref() {
            let extent = self::vulkan::swapchain::clamp_extent(
                (self.physical.0 as u32, self.physical.1 as u32),
                (sc.caps.current_extent.width, sc.caps.current_extent.height),
                (
                    sc.caps.min_image_extent.width,
                    sc.caps.min_image_extent.height,
                ),
                (
                    sc.caps.max_image_extent.width,
                    sc.caps.max_image_extent.height,
                ),
            );
            if extent != (self.physical.0 as u32, self.physical.1 as u32) {
                self.create_target((extent.0 as usize, extent.1 as usize))?;
            }
        }
        self.free_all_text_fb_sets();
        // Text framebuffers reference the old swapchain views.
        self.destroy_present_text_fbs();
        let desired = (self.physical.0 as u32, self.physical.1 as u32);
        let depth_view = self
            .depth_image
            .as_ref()
            .map(|depth| depth.view)
            .unwrap_or(VK_NULL_HANDLE);
        let passes = self.passes_present.as_ref().expect("present passes");
        match self.swapchain.as_mut() {
            Some(sc) => sc.recreate(&self.ctx, passes, depth_view, desired),
            None => Ok(()),
        }?;
        let needs_text_rebuild = self.swapchain.as_ref().is_some_and(|sc| {
            self.present_text_fbs.is_empty()
                || self.scratch_present_format != sc.format
                || self.scratch_present_extent != (sc.extent.width, sc.extent.height)
        });
        if needs_text_rebuild {
            self.rebuild_present_text()?;
        }
        self.swapchain_dirty = false;
        Ok(())
    }

    fn present_render_pass(&self) -> VkRenderPass {
        self.passes_present
            .as_ref()
            .map_or(self.passes_off.clear, |passes| passes.clear)
    }

    fn present_pipeline_handle(&self) -> VkPipeline {
        self.present_pipeline
            .as_ref()
            .map_or(self.pipeline.pipeline, |pipe| pipe.pipeline)
    }

    fn present_targets(&self) -> (VkRenderPass, VkPipeline) {
        (self.present_render_pass(), self.present_pipeline_handle())
    }

    /// Appends one clip-writer quad (NDC corners) and
    /// returns its first index. The same quad serves the
    /// push (increment) and pop (decrement) draws.
    fn append_clip_quad(&mut self, corners: [(f32, f32); 4]) -> u32 {
        let base = (self.clip_vertices.len() / 2) as u32;
        let first_index = self.clip_indices.len() as u32;
        for (x, y) in corners {
            self.clip_vertices.extend_from_slice(&[x, y]);
        }
        self.clip_indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        first_index
    }

    fn ensure_clip_capacity(&mut self, verts_bytes: usize, indices_bytes: usize) -> GpuResult<()> {
        let cur_v = self
            .clip_vertex_buffer
            .as_ref()
            .map_or(0, |b| b.size as usize);
        if cur_v < verts_bytes {
            self.clip_vertex_buffer = None;
            self.clip_vertex_buffer = Some(GpuBuffer::create(
                &self.ctx,
                verts_bytes.max(32) as VkDeviceSize,
                VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?);
        }
        let cur_i = self
            .clip_index_buffer
            .as_ref()
            .map_or(0, |b| b.size as usize);
        if cur_i < indices_bytes {
            self.clip_index_buffer = None;
            self.clip_index_buffer = Some(GpuBuffer::create(
                &self.ctx,
                indices_bytes.max(24) as VkDeviceSize,
                VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
            )?);
        }
        self.refresh_memory_stat();
        Ok(())
    }

    /// Appends one coverage-mask quad (56-float vertices +
    /// 6 indices) and returns its first index. Solid brushes
    /// (grad kind 0) are encoded as a two-stop linear ramp
    /// so the shader has a single sampling path.
    fn append_vector_quad(&mut self, pp: &PreparedPath, grad: &GradAttrs) -> u32 {
        let base = (self.vector_vertices.len() / 56) as u32;
        let first_index = self.vector_indices.len() as u32;
        let phys_w = self.physical.0.max(1) as f32;
        let phys_h = self.physical.1.max(1) as f32;
        let density = if self.density > 0.0 {
            self.density
        } else {
            1.0
        };
        let (x, y) = (pp.x as f32, pp.y as f32);
        let (x1, y1) = (x + pp.w as f32, y + pp.h as f32);
        let (mut stops, mut positions, mut count, mut kind) =
            (grad.stops, grad.positions, grad.count, grad.kind);
        if kind < 0.5 {
            let a = grad.top[3];
            let pm = [grad.top[0] * a, grad.top[1] * a, grad.top[2] * a, a];
            stops[0] = pm;
            stops[1] = pm;
            positions = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            count = 2.0;
            kind = 1.0;
        }
        let corners = [
            (x, y, 0.0f32, 0.0f32),
            (x1, y, 1.0, 0.0),
            (x1, y1, 1.0, 1.0),
            (x, y1, 0.0, 1.0),
        ];
        for (px, py, u, v) in corners {
            self.vector_vertices.extend_from_slice(&[
                px / phys_w * 2.0 - 1.0,
                py / phys_h * 2.0 - 1.0,
                px / density,
                py / density,
                u,
                v,
                grad.from[0],
                grad.from[1],
                grad.to[0],
                grad.to[1],
                grad.center[0],
                grad.center[1],
                grad.radius,
                kind,
            ]);
            for stop in &stops {
                self.vector_vertices.extend_from_slice(stop);
            }
            self.vector_vertices.extend_from_slice(&positions[0..4]);
            self.vector_vertices.extend_from_slice(&positions[4..8]);
            self.vector_vertices.extend_from_slice(&[count, 0.0]);
        }
        self.vector_indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
        ]);
        first_index
    }

    /// Appends one SDF rect (57-float vertices + 6 indices)
    /// to the frame's vertex/index staging slices. Recording
    /// happens in flush_rect_batch (batched indexed draw).
    fn append_rect(&mut self, rect: Rect, grad: &GradAttrs, radius: f32) {
        let base = (self.vertices.len() / RECT_VERTEX_FLOATS) as u32;
        let (x, y) = (rect.x, rect.y);
        let (x1, y1) = (rect.x + rect.width, rect.y + rect.height);
        let phys_w = self.physical.0.max(1) as f32;
        let phys_h = self.physical.1.max(1) as f32;
        for (px, py) in [(x, y), (x1, y), (x1, y1), (x, y1)] {
            let nx = px / phys_w * 2.0 - 1.0;
            let ny = py / phys_h * 2.0 - 1.0;
            self.vertices.extend_from_slice(&[
                nx,
                ny,
                px,
                py,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                radius,
                grad.top[0],
                grad.top[1],
                grad.top[2],
                grad.top[3],
                grad.bottom[0],
                grad.bottom[1],
                grad.bottom[2],
                grad.bottom[3],
                grad.from[0],
                grad.from[1],
                grad.to[0],
                grad.to[1],
                grad.center[0],
                grad.center[1],
                grad.radius,
                grad.kind,
            ]);
            for stop in grad.stops {
                self.vertices.extend_from_slice(&stop);
            }
            self.vertices.extend_from_slice(&grad.positions);
            self.vertices.push(grad.count);
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Explicit readback (finish_frame offscreen path, or
    /// Frame::readback in native mode): copies the current
    /// render target (offscreen image or presented swapchain
    /// image, barrier-transitioned) into the CPU mirror.
    fn readback(&mut self) -> GpuResult<()> {
        if self.swapchain.is_some() {
            return self.readback_presented();
        }
        if self.color_image.is_none() || self.physical.0 == 0 || self.physical.1 == 0 {
            return Ok(());
        }
        // SAFETY: same invariants as execute_inner; the copy
        // source layout is the renderpass final layout.
        unsafe {
            let readback_started = Instant::now();
            self.commands.wait_previous(&self.ctx)?;
            self.read_timestamps(self.query_pool);
            self.commands.begin(&self.ctx)?;
            let cmd = self.commands.buffer;
            let lib = &self.ctx.lib;
            let copy = self.copy_region();
            let image = self.color_image.as_ref().expect("checked above").image;
            let readback = self
                .readback_buffer
                .as_ref()
                .expect("created with target")
                .buffer;
            lib.dev(&lib.cmd_copy_image_to_buffer, "vkCmdCopyImageToBuffer")?(
                cmd,
                image,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                readback,
                1,
                &copy,
            );
            self.commands.submit(&self.ctx)?;
            self.commands.wait_previous(&self.ctx)?;
            self.finish_mirror(readback_started)?;
            Ok(())
        }
    }

    fn copy_region(&self) -> VkBufferImageCopy {
        VkBufferImageCopy {
            buffer_offset: 0,
            buffer_row_length: 0,
            buffer_image_height: 0,
            image_subresource: VkImageSubresourceLayers {
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            },
            image_offset: VkOffset3D { x: 0, y: 0, z: 0 },
            image_extent: VkExtent3D {
                width: self.physical.0 as u32,
                height: self.physical.1 as u32,
                depth: 1,
            },
        }
    }

    /// Maps the readback buffer into the mirror (caller has
    /// waited for the copy submission) and updates stats.
    fn finish_mirror(&mut self, readback_started: Instant) -> GpuResult<()> {
        // SAFETY: copy submission fenced+waited by caller;
        // buffer is host-visible/coherent/cached.
        unsafe {
            let buffer = self.readback_buffer.as_mut().expect("created with target");
            let mapped = buffer.map(&self.ctx)?;
            let bytes = std::slice::from_raw_parts(mapped, self.mirror.len() * 4);
            for (pixel, rgba) in self.mirror.iter_mut().zip(bytes.as_chunks::<4>().0) {
                *pixel = Color(rgba[0], rgba[1], rgba[2]);
            }
            buffer.unmap(&self.ctx);
            self.mirror_valid = true;
            self.stats.readbacks += 1;
            self.stats.transfer_bytes = (self.physical.0 * self.physical.1 * 4) as u64;
            self.stats.readback_duration = readback_started.elapsed();
            Ok(())
        }
    }

    /// Native-mode explicit readback: barrier the presented
    /// swapchain image to TRANSFER_SRC, copy, barrier back.
    /// Contents are stable here (not yet reacquired).
    fn readback_presented(&mut self) -> GpuResult<()> {
        // SAFETY: slot fence waited before touching the pool;
        // barriers bracket the copy inside one submission.
        unsafe {
            let readback_started = Instant::now();
            let slot_idx = self.last_present_slot;
            self.frame_slots[slot_idx]
                .resources
                .wait_previous(&self.ctx)?;
            let slot_pool = self.frame_slots[slot_idx].query_pool;
            self.read_timestamps(slot_pool);
            if self.swapchain_dirty {
                self.idle();
                self.recreate_swapchain()?;
            }
            let sc = self.swapchain.as_ref().expect("present path");
            let image = sc.images[self.last_image_index];
            let extent = sc.extent;
            self.commands.begin(&self.ctx)?;
            let cmd = self.commands.buffer;
            let lib = &self.ctx.lib;
            let barrier_to_transfer = VkImageMemoryBarrier {
                s_type: VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
                p_next: std::ptr::null(),
                src_access_mask: 0,
                dst_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
                old_layout: VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
                new_layout: VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
                image,
                subresource_range: VkImageSubresourceRange {
                    aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                },
            };
            let barrier_back = VkImageMemoryBarrier {
                src_access_mask: VK_ACCESS_TRANSFER_READ_BIT,
                dst_access_mask: 0,
                old_layout: VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                new_layout: VK_IMAGE_LAYOUT_PRESENT_SRC_KHR,
                ..barrier_to_transfer
            };
            let barrier_fn = lib.dev(&lib.cmd_pipeline_barrier, "vkCmdPipelineBarrier")?;
            barrier_fn(
                cmd,
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &barrier_to_transfer,
            );
            let copy = VkBufferImageCopy {
                buffer_offset: 0,
                buffer_row_length: 0,
                buffer_image_height: 0,
                image_subresource: VkImageSubresourceLayers {
                    aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                },
                image_offset: VkOffset3D { x: 0, y: 0, z: 0 },
                image_extent: VkExtent3D {
                    width: extent.width,
                    height: extent.height,
                    depth: 1,
                },
            };
            let readback = self
                .readback_buffer
                .as_ref()
                .expect("created with target")
                .buffer;
            lib.dev(&lib.cmd_copy_image_to_buffer, "vkCmdCopyImageToBuffer")?(
                cmd,
                image,
                VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                readback,
                1,
                &copy,
            );
            barrier_fn(
                cmd,
                VK_PIPELINE_STAGE_TRANSFER_BIT,
                VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
                0,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                1,
                &barrier_back,
            );
            self.commands.submit(&self.ctx)?;
            self.commands.wait_previous(&self.ctx)?;
            self.finish_mirror(readback_started)?;
            Ok(())
        }
    }

    /// Reads GPU timestamps from `pool` (its fence already
    /// waited by the caller). No-op when unavailable.
    fn read_timestamps(&mut self, pool: VkQueryPool) {
        if pool.is_null() || self.ctx.info.timestamp_period <= 0.0 {
            return;
        }
        // SAFETY: pool/results are this backend's own; the
        // owning fence was waited, results are ready (WAIT
        // flag belt-and-braces).
        unsafe {
            let Ok(get_results) = self.ctx.lib.dev(
                &self.ctx.lib.get_query_pool_results,
                "vkGetQueryPoolResults",
            ) else {
                return;
            };
            let mut ticks = [0u64; 2];
            let result = get_results(
                self.ctx.device,
                pool,
                0,
                2,
                std::mem::size_of_val(&ticks),
                ticks.as_mut_ptr().cast::<std::os::raw::c_void>(),
                8,
                VK_QUERY_RESULT_64_BIT | VK_QUERY_RESULT_WAIT_BIT,
            );
            if result == VK_SUCCESS && ticks[1] >= ticks[0] {
                let delta =
                    (ticks[1] - ticks[0]) as f64 * f64::from(self.ctx.info.timestamp_period);
                self.stats.gpu_time_ns = delta.round() as u64;
            }
        }
    }
}

/// One frame-in-flight slot (native present mode): its own
/// command resources, acquire semaphore and timestamp pool.
struct FrameSlot {
    resources: CommandResources,
    acquire_sem: VkSemaphore,
    query_pool: VkQueryPool,
    device: VkDevice,
    destroy_semaphore: Option<self::vulkan::loader::PFN_vkDestroySemaphore>,
    destroy_query_pool: Option<self::vulkan::loader::PFN_vkDestroyQueryPool>,
}

impl Drop for FrameSlot {
    fn drop(&mut self) {
        // SAFETY: backend idles the device before fields drop.
        unsafe {
            if !self.acquire_sem.is_null() {
                if let Some(destroy) = self.destroy_semaphore {
                    destroy(self.device, self.acquire_sem, std::ptr::null());
                }
                self.acquire_sem = VK_NULL_HANDLE;
            }
            if !self.query_pool.is_null() {
                if let Some(destroy) = self.destroy_query_pool {
                    destroy(self.device, self.query_pool, std::ptr::null());
                }
                self.query_pool = VK_NULL_HANDLE;
            }
        }
    }
}

fn create_semaphore(ctx: &VulkanContext) -> GpuResult<VkSemaphore> {
    // SAFETY: stack create-info; checked result.
    unsafe {
        let create = ctx
            .lib
            .dev(&ctx.lib.create_semaphore, "vkCreateSemaphore")?;
        let info = VkSemaphoreCreateInfo {
            s_type: VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO,
            p_next: std::ptr::null(),
            flags: 0,
        };
        let mut semaphore: VkSemaphore = VK_NULL_HANDLE;
        check(
            create(ctx.device, &info, std::ptr::null(), &mut semaphore),
            "vkCreateSemaphore",
        )?;
        Ok(semaphore)
    }
}

fn texture_key(image: &crate::widgets::RgbImage) -> TextureKey {
    (
        image.pixels.as_ptr() as usize,
        image.pixels.len(),
        image.width as u32,
        image.height as u32,
    )
}

/// Cover-fit UV sub-rectangle (matches the CPU painter's
/// cover sampling): the largest centered region of the
/// image with the destination's aspect ratio.
pub(crate) fn cover_uv(rect_w: f32, rect_h: f32, img_w: f32, img_h: f32) -> ([f32; 2], [f32; 2]) {
    if !(rect_w > 0.0 && rect_h > 0.0 && img_w > 0.0 && img_h > 0.0)
        || !rect_w.is_finite()
        || !rect_h.is_finite()
        || !img_w.is_finite()
        || !img_h.is_finite()
    {
        return ([0.0, 0.0], [1.0, 1.0]);
    }
    let scale = (rect_w / img_w).max(rect_h / img_h);
    let shown_w = rect_w / (scale * img_w);
    let shown_h = rect_h / (scale * img_h);
    (
        [0.5 - shown_w / 2.0, 0.5 - shown_h / 2.0],
        [shown_w, shown_h],
    )
}

/// Largest power-of-two atlas page dimension the device
/// supports, capped at 1024 (caller checks >= 256).
fn page_dim_for_device(max_image_dimension_2d: u32) -> u32 {
    let mut dim = 256;
    while dim < 1024 && dim * 2 <= max_image_dimension_2d {
        dim *= 2;
    }
    dim
}

fn create_sampler(ctx: &VulkanContext) -> GpuResult<VkSampler> {
    // SAFETY: stack create-info; checked result.
    unsafe {
        let create = ctx.lib.dev(&ctx.lib.create_sampler, "vkCreateSampler")?;
        let info = VkSamplerCreateInfo {
            s_type: VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO,
            p_next: std::ptr::null(),
            flags: 0,
            // NEAREST matches the CPU painter's point sampling
            // for scaled images (05B parity); LINEAR would
            // blur texel blocks the CPU keeps sharp.
            mag_filter: VK_FILTER_NEAREST,
            min_filter: VK_FILTER_NEAREST,
            mipmap_mode: VK_SAMPLER_MIPMAP_MODE_LINEAR,
            address_mode_u: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            address_mode_v: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            address_mode_w: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            mip_lod_bias: 0.0,
            anisotropy_enable: VK_FALSE,
            max_anisotropy: 1.0,
            compare_enable: VK_FALSE,
            compare_op: 7, // ALWAYS
            min_lod: 0.0,
            max_lod: 0.0,
            border_color: 0,
            unnormalized_coordinates: VK_FALSE,
        };
        let mut sampler: VkSampler = VK_NULL_HANDLE;
        check(
            create(ctx.device, &info, std::ptr::null(), &mut sampler),
            "vkCreateSampler",
        )?;
        Ok(sampler)
    }
}

fn create_descriptor_pool(ctx: &VulkanContext) -> GpuResult<VkDescriptorPool> {
    // SAFETY: stack create-info; checked result.
    unsafe {
        let create = ctx
            .lib
            .dev(&ctx.lib.create_descriptor_pool, "vkCreateDescriptorPool")?;
        // Sized for the bounded caches (textures + path
        // masks, plain + stencil sets, plus deferred
        // retirements): allocation failure still retries
        // after a forced retire flush (see alloc_sampler_set).
        let sizes = [
            VkDescriptorPoolSize {
                ty: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
                descriptor_count: 8192,
            },
            VkDescriptorPoolSize {
                ty: VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT,
                descriptor_count: 256,
            },
        ];
        let info = VkDescriptorPoolCreateInfo {
            s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
            p_next: std::ptr::null(),
            flags: VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT,
            max_sets: 8192,
            pool_size_count: sizes.len() as u32,
            p_pool_sizes: sizes.as_ptr(),
        };
        let mut pool: VkDescriptorPool = VK_NULL_HANDLE;
        check(
            create(ctx.device, &info, std::ptr::null(), &mut pool),
            "vkCreateDescriptorPool",
        )?;
        Ok(pool)
    }
}

fn create_query_pool(ctx: &VulkanContext) -> GpuResult<VkQueryPool> {
    // SAFETY: stack create-info; checked result.
    unsafe {
        let create = ctx
            .lib
            .dev(&ctx.lib.create_query_pool, "vkCreateQueryPool")?;
        let info = VkQueryPoolCreateInfo {
            s_type: VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO,
            p_next: std::ptr::null(),
            flags: 0,
            query_type: VK_QUERY_TYPE_TIMESTAMP,
            query_count: 2,
            pipeline_statistics: 0,
        };
        let mut pool: VkQueryPool = VK_NULL_HANDLE;
        check(
            create(ctx.device, &info, std::ptr::null(), &mut pool),
            "vkCreateQueryPool",
        )?;
        Ok(pool)
    }
}

fn make_frame_slot(ctx: &VulkanContext) -> GpuResult<FrameSlot> {
    let resources = CommandResources::create(ctx)?;
    let acquire_sem = create_semaphore(ctx)?;
    let query_pool = create_query_pool(ctx)?;
    Ok(FrameSlot {
        resources,
        acquire_sem,
        query_pool,
        device: ctx.device,
        destroy_semaphore: ctx.lib.destroy_semaphore,
        destroy_query_pool: ctx.lib.destroy_query_pool,
    })
}

/// First unsupported operation in a scene, or None when
/// the GPU backend can execute it all. Single source of
/// truth for strict-GPU rejection, diagnostics and tests.
/// (`density` is kept for signature stability with older
/// callers; support no longer depends on it.)
pub(crate) fn scene_unsupported_op(
    commands: &[DrawCommand<'_>],
    _density: f32,
) -> Option<&'static str> {
    // Clip-kind stack (true = transformed): stencil depth
    // is an 8-bit counter; nesting beyond the limit below
    // is rejected explicitly instead of clamping silently.
    let mut clip_kinds: Vec<bool> = Vec::new();
    for command in commands {
        let unsupported = match command {
            DrawCommand::Clear(_) | DrawCommand::FillRoundedRect { .. } => None,
            DrawCommand::PushClip(_) => {
                clip_kinds.push(false);
                None
            }
            DrawCommand::PopClip => {
                clip_kinds.pop();
                None
            }
            DrawCommand::PushTransformedClip { .. } => {
                let depth = clip_kinds.iter().filter(|&&t| t).count();
                clip_kinds.push(true);
                if depth >= 200 {
                    Some("TransformedClip")
                } else {
                    None
                }
            }
            DrawCommand::DrawImage { .. } => None,
            DrawCommand::DrawText { .. } => None,
            DrawCommand::DrawPath {
                path,
                transform,
                paint,
            } => {
                let ok = paint.blend_mode == crate::core::BlendMode::SourceOver
                    && paint.is_finite()
                    && path.is_finite()
                    && gradient_stop_count(paint) <= 8
                    && pack_gradient(paint, *transform).is_some();
                if ok { None } else { Some("DrawPath") }
            }
            DrawCommand::DrawShadow { .. } => Some("DrawShadow"),
            DrawCommand::BeginLayer { .. } => Some("BeginLayer"),
            DrawCommand::EndLayer => Some("EndLayer"),
            DrawCommand::DrawBackdropBlur { .. } => Some("DrawBackdropBlur"),
            DrawCommand::PushOpacityMask(_) => Some("PushOpacityMask"),
            DrawCommand::PopOpacityMask => Some("PopOpacityMask"),
        };
        if let Some(op) = unsupported {
            return Some(op);
        }
    }
    None
}

/// One glyph quad prepared for the text pipeline
/// (physical pixel position + atlas UVs + page).
#[derive(Clone, Copy)]
struct PreparedGlyphQuad {
    page: usize,
    uv: [f32; 4],
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

/// A prepared text run: glyph quads sharing color/gamma.
struct PreparedRun {
    quads: Vec<PreparedGlyphQuad>,
    color: Color,
    gamma_linear: bool,
}

/// One prepared vector path: coverage-mask descriptor set
/// plus the mask's physical rect (origin/extent). A zero
/// width/height means "prepared, rasterizes to nothing".
#[derive(Clone, Copy)]
struct PreparedPath {
    set: VkDescriptorSet,
    set_stencil: VkDescriptorSet,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// One entry of the record-time clip stack (mirrors the
/// backend axis clip stack; transformed entries reference
/// their clip-writer quad in the clip vertex buffers).
enum ClipEntry {
    Axis,
    Transformed { first_index: u32 },
}

/// Per-command prepared data for one frame (text runs and
/// vector-path masks, aligned with the command stream).
struct PreparedScene {
    text: Vec<Option<PreparedRun>>,
    paths: Vec<Option<PreparedPath>>,
}

/// Packed gradient data for one rect vertex group
/// (see shaders/rect.vert layout; stops premultiplied).
#[derive(Clone, Copy)]
struct GradAttrs {
    kind: f32,
    from: [f32; 2],
    to: [f32; 2],
    center: [f32; 2],
    radius: f32,
    top: [f32; 4],
    bottom: [f32; 4],
    stops: [[f32; 4]; 8],
    positions: [f32; 8],
    count: f32,
}

impl GradAttrs {
    fn blank() -> Self {
        Self {
            kind: 0.0,
            from: [0.0; 2],
            to: [0.0; 2],
            center: [0.0; 2],
            radius: 0.0,
            top: [0.0; 4],
            bottom: [0.0; 4],
            stops: [[0.0; 4]; 8],
            positions: [0.0; 8],
            count: 0.0,
        }
    }
}

fn premult4(color: Color, alpha: u8) -> [f32; 4] {
    let p = Premultiplied::from_color_a(ColorA::new(color.0, color.1, color.2, alpha));
    [
        f32::from(p.r) / 255.0,
        f32::from(p.g) / 255.0,
        f32::from(p.b) / 255.0,
        f32::from(p.a) / 255.0,
    ]
}

fn straight4(color: Color, alpha: f32) -> [f32; 4] {
    [
        f32::from(color.0) / 255.0,
        f32::from(color.1) / 255.0,
        f32::from(color.2) / 255.0,
        alpha,
    ]
}

/// Vertical two-stop pack (FillRoundedRect fast path).
fn pack_vertical(top: Color, bottom: Color, opacity: u8) -> GradAttrs {
    let a = f32::from(opacity) / 255.0;
    GradAttrs {
        top: straight4(top, a),
        bottom: straight4(bottom, a),
        ..GradAttrs::blank()
    }
}

/// Packs a `Paint` brush into shader gradient form.
/// Returns None when the stop count exceeds the shader's
/// fixed 8 (never truncated silently: the caller counts it
/// as unsupported and strict mode rejects the scene).
fn pack_gradient(paint: &Paint, transform: crate::core::Transform2D) -> Option<GradAttrs> {
    use crate::core::{BlendMode, Brush};
    if paint.blend_mode != BlendMode::SourceOver {
        return None;
    }
    let map = |point: crate::core::Point| {
        let p = transform.map_point(point);
        [p.x, p.y]
    };
    let scale = {
        let det = transform.determinant().abs().sqrt();
        if det.is_finite() && det > 0.0 {
            det
        } else {
            1.0
        }
    };
    let scaled_alpha =
        |alpha: u8| -> u8 { ((u32::from(alpha) * u32::from(paint.opacity) + 127) / 255) as u8 };
    let mut grad = GradAttrs::blank();
    match &paint.brush {
        Brush::Solid(color) => {
            let a = f32::from(paint.opacity) / 255.0;
            grad.top = straight4(*color, a);
            grad.bottom = grad.top;
        }
        Brush::LinearGradient {
            from,
            to,
            top,
            bottom,
        } => {
            grad.kind = 1.0;
            grad.from = map(*from);
            grad.to = map(*to);
            grad.stops[0] = premult4(*top, scaled_alpha(255));
            grad.stops[1] = premult4(*bottom, scaled_alpha(255));
            grad.positions[1] = 1.0;
            grad.count = 2.0;
            grad.top = straight4(*top, f32::from(paint.opacity) / 255.0);
            grad.bottom = straight4(*bottom, f32::from(paint.opacity) / 255.0);
        }
        Brush::LinearGradientMulti { from, to, stops } => {
            if stops.len() > 8 || stops.is_empty() {
                return None;
            }
            grad.kind = 1.0;
            grad.from = map(*from);
            grad.to = map(*to);
            for (i, stop) in stops.iter().enumerate() {
                grad.stops[i] = premult4(stop.color, scaled_alpha(stop.alpha));
                grad.positions[i] = stop.position;
            }
            grad.count = stops.len() as f32;
        }
        Brush::RadialGradient {
            center,
            radius,
            stops,
        } => {
            if stops.len() > 8 || stops.is_empty() {
                return None;
            }
            grad.kind = 2.0;
            grad.center = map(*center);
            grad.radius = *radius * scale;
            for (i, stop) in stops.iter().enumerate() {
                grad.stops[i] = premult4(stop.color, scaled_alpha(stop.alpha));
                grad.positions[i] = stop.position;
            }
            grad.count = stops.len() as f32;
        }
    }
    Some(grad)
}

/// Stop count of a paint's brush (compat checks; 0/2 for
/// solid/linear, stops.len() for multi/radial).
fn gradient_stop_count(paint: &Paint) -> usize {
    use crate::core::Brush;
    match &paint.brush {
        Brush::Solid(_) => 0,
        Brush::LinearGradient { .. } => 2,
        Brush::LinearGradientMulti { stops, .. } | Brush::RadialGradient { stops, .. } => {
            stops.len()
        }
    }
}

/// Detects an axis-aligned rectangle `DrawPath` (single
/// flattened contour whose points all lie on its bounding
/// box with all four corners present) and returns its rect
/// in device logical coordinates. Anything else (circles,
/// curves, rotated rects, holes) is None — 05C territory.
pub(crate) fn path_rect_logical(
    path: &crate::core::Path,
    transform: crate::core::Transform2D,
    density: f32,
) -> Option<Rect> {
    use crate::engine::raster::curves;
    let total = crate::core::Transform2D::from_scale(density, density).concat(transform);
    let contours = curves::flatten(path, total, 1.0);
    if contours.len() != 1 {
        return None;
    }
    let points = &contours[0].points;
    if points.len() < 4 {
        return None;
    }
    let mut distinct: Vec<(f32, f32)> = Vec::new();
    for &point in points {
        if !point.0.is_finite() || !point.1.is_finite() {
            return None;
        }
        if !distinct
            .iter()
            .any(|&(x, y)| (x - point.0).abs() < 0.01 && (y - point.1).abs() < 0.01)
        {
            distinct.push(point);
        }
    }
    if distinct.len() != 4 {
        return None;
    }
    let min_x = distinct.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
    let max_x = distinct
        .iter()
        .map(|p| p.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_y = distinct.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let max_y = distinct
        .iter()
        .map(|p| p.1)
        .fold(f32::NEG_INFINITY, f32::max);
    for &(x, y) in &distinct {
        // Every point must be a bounding-box corner (a
        // rotated rectangle's corners merely touch edges).
        let at_corner = ((x - min_x).abs() < 0.51 || (x - max_x).abs() < 0.51)
            && ((y - min_y).abs() < 0.51 || (y - max_y).abs() < 0.51);
        if !at_corner {
            return None;
        }
    }
    if density <= 0.0 || !density.is_finite() {
        return None;
    }
    Some(Rect::new(
        min_x / density,
        min_y / density,
        (max_x - min_x) / density,
        (max_y - min_y) / density,
    ))
}

fn color_to_f32(color: Color) -> [f32; 4] {
    [
        f32::from(color.0) / 255.0,
        f32::from(color.1) / 255.0,
        f32::from(color.2) / 255.0,
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Brush, GradientStop, Path, Point};

    #[test]
    fn pack_gradient_kinds_and_stops() {
        let vertical = pack_vertical(Color(255, 0, 0), Color(0, 0, 255), 255);
        assert_eq!(vertical.kind, 0.0);
        assert_eq!(vertical.count, 0.0);

        let multi = pack_gradient(
            &Paint {
                brush: Brush::linear_multi(
                    Point::new(0.0, 0.0),
                    Point::new(10.0, 0.0),
                    vec![
                        GradientStop::new(0.0, Color(255, 0, 0)),
                        GradientStop::with_alpha(0.5, Color(0, 255, 0), 128),
                        GradientStop::new(1.0, Color(0, 0, 255)),
                    ],
                ),
                ..Paint::default()
            },
            crate::core::Transform2D::IDENTITY,
        )
        .expect("multi packs");
        assert_eq!(multi.kind, 1.0);
        assert_eq!(multi.count, 3.0);
        assert_eq!(multi.positions[1], 0.5);
        // Middle stop premultiplied at alpha 128: green ~0.5.
        assert!(
            (multi.stops[1][1] - 0.5).abs() < 0.01,
            "{:?}",
            multi.stops[1]
        );
        assert!((multi.stops[1][3] - 128.0 / 255.0).abs() < 0.01);

        let radial = pack_gradient(
            &Paint {
                brush: Brush::radial(
                    Point::new(5.0, 5.0),
                    10.0,
                    vec![GradientStop::new(0.0, Color(9, 9, 9))],
                ),
                ..Paint::default()
            },
            crate::core::Transform2D::from_translation(100.0, 50.0),
        )
        .expect("radial packs");
        assert_eq!(radial.kind, 2.0);
        assert_eq!(radial.center, [105.0, 55.0]);

        // More than 8 stops: None (never truncated).
        let many = pack_gradient(
            &Paint {
                brush: Brush::linear_multi(
                    Point::new(0.0, 0.0),
                    Point::new(1.0, 0.0),
                    (0..9)
                        .map(|i| GradientStop::new(i as f32 / 8.0, Color(0, 0, 0)))
                        .collect(),
                ),
                ..Paint::default()
            },
            crate::core::Transform2D::IDENTITY,
        );
        assert!(many.is_none());
    }

    #[test]
    fn path_rect_detection_accepts_only_axis_aligned_rects() {
        let mut rect = Path::new();
        rect.add_rect(Rect::new(10.0, 20.0, 30.0, 40.0));
        assert_eq!(
            path_rect_logical(&rect, crate::core::Transform2D::IDENTITY, 1.0),
            Some(Rect::new(10.0, 20.0, 30.0, 40.0))
        );
        assert_eq!(
            path_rect_logical(&rect, crate::core::Transform2D::IDENTITY, 2.0),
            Some(Rect::new(10.0, 20.0, 30.0, 40.0))
        );
        let mut circle = Path::new();
        circle.add_circle(Point::new(25.0, 25.0), 10.0);
        assert_eq!(
            path_rect_logical(&circle, crate::core::Transform2D::IDENTITY, 1.0),
            None
        );
        let rotated = crate::core::Transform2D::from_rotation(std::f32::consts::FRAC_PI_6);
        assert_eq!(path_rect_logical(&rect, rotated, 1.0), None);
    }

    #[test]
    fn cover_uv_crops_centered() {
        let (min, size) = cover_uv(200.0, 50.0, 100.0, 100.0);
        assert!((size[0] - 1.0).abs() < 1e-6);
        assert!((size[1] - 0.25).abs() < 1e-6);
        assert!((min[1] - 0.375).abs() < 1e-6);
        let (min, size) = cover_uv(100.0, 100.0, 50.0, 50.0);
        assert_eq!(min, [0.0, 0.0]);
        assert_eq!(size, [1.0, 1.0]);
        assert_eq!(cover_uv(0.0, 10.0, 10.0, 10.0), ([0.0, 0.0], [1.0, 1.0]));
    }

    #[test]
    fn scene_compat_classifies_operations() {
        assert_eq!(scene_unsupported_op(&[], 1.0), None);
        let mut path = Path::new();
        path.add_circle(Point::new(5.0, 5.0), 3.0);
        // Vector paths (05C coverage masks) are supported.
        let scene = vec![DrawCommand::DrawPath {
            path: path.clone(),
            transform: crate::core::Transform2D::IDENTITY,
            paint: Paint::solid(Color(1, 2, 3)),
        }];
        assert_eq!(scene_unsupported_op(&scene, 1.0), None);
        // Non-SourceOver blends stay explicitly unsupported.
        let scene = vec![DrawCommand::DrawPath {
            path,
            transform: crate::core::Transform2D::IDENTITY,
            paint: Paint {
                blend_mode: crate::core::BlendMode::Multiply,
                ..Paint::solid(Color(1, 2, 3))
            },
        }];
        assert_eq!(scene_unsupported_op(&scene, 1.0), Some("DrawPath"));
        // Transformed clips (stencil) are supported.
        let scene = vec![
            DrawCommand::PushTransformedClip {
                rect: Rect::new(0.0, 0.0, 10.0, 10.0),
                transform: crate::core::Transform2D::IDENTITY,
            },
            DrawCommand::PopClip,
        ];
        assert_eq!(scene_unsupported_op(&scene, 1.0), None);
        // Layers remain unsupported on GPU.
        let scene = vec![DrawCommand::BeginLayer {
            options: crate::core::LayerOptions::default(),
            bounds: Some(Rect::new(0.0, 0.0, 10.0, 10.0)),
        }];
        assert_eq!(scene_unsupported_op(&scene, 1.0), Some("BeginLayer"));
    }
}
