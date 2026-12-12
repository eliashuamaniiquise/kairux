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

mod texture_cache;
pub(super) mod vulkan;

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::Color;
use crate::core::{ColorA, Paint, Premultiplied, Rect};
use crate::typography::{FontManager, FontManagerError};

use self::texture_cache::{GpuTexture, TextureCache, TextureKey};
use self::vulkan::commands::CommandResources;
use self::vulkan::ffi::*;
use self::vulkan::instance::VulkanContext;
use self::vulkan::loader::{GpuError, GpuResult, check};
use self::vulkan::memory::{GpuBuffer, GpuImage};
use self::vulkan::pipeline::{GpuImagePipeline, GpuPipeline, create_framebuffer};
use super::super::commands::DrawCommand;
use super::super::frame::GpuInfo;
use super::super::painter::RoundedRect;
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
    framebuffer: VkFramebuffer,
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
        let pipeline = GpuPipeline::create(&ctx, VK_FORMAT_R8G8B8A8_UNORM)?;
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
            color_image: None,
            framebuffer: VK_NULL_HANDLE,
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
        self.destroy_framebuffer_now();
        self.color_image = None;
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
        let framebuffer = create_framebuffer(
            &self.ctx,
            self.pipeline.render_pass,
            image.view,
            width as u32,
            height as u32,
        )?;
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
        self.framebuffer = framebuffer;
        self.color_image = Some(image);
        self.readback_buffer = Some(readback);
        self.physical = physical;
        self.mirror = vec![self.background; count];
        self.refresh_memory_stat();
        Ok(())
    }

    fn destroy_framebuffer_now(&mut self) {
        if !self.framebuffer.is_null() {
            // SAFETY: framebuffer created by this backend.
            unsafe {
                if let Some(destroy) = self.destroy_framebuffer {
                    destroy(self.ctx.device, self.framebuffer, std::ptr::null());
                }
            }
            self.framebuffer = VK_NULL_HANDLE;
        }
    }

    fn refresh_memory_stat(&mut self) {
        let mut bytes = 0usize;
        if let Some(image) = &self.color_image {
            bytes += image.bytes;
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
    }

    fn execute(
        &mut self,
        commands: &[DrawCommand<'_>],
        _fonts: &mut FontManager,
    ) -> Result<(), FontManagerError> {
        let started = Instant::now();
        if let Err(error) = self.execute_inner(commands) {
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
            Err(_) => return false,
        };
        let present_pipeline = if query.format != VK_FORMAT_R8G8B8A8_UNORM {
            match GpuPipeline::create(&self.ctx, query.format) {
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
        let render_pass = present_pipeline
            .as_ref()
            .map_or(self.pipeline.render_pass, |pipe| pipe.render_pass);
        if self
            .ensure_image_pipeline_for_format(query.format, render_pass)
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
        let swapchain = match self::vulkan::swapchain::Swapchain::create(
            &self.ctx,
            query,
            render_pass,
            None,
            desired,
        ) {
            Ok(sc) => sc,
            Err(_) => return false,
        };
        let mut slots = Vec::new();
        for _ in 0..2 {
            match make_frame_slot(&self.ctx) {
                Ok(slot) => slots.push(slot),
                Err(_) => return false,
            }
        }
        self.present_pipeline = present_pipeline;
        self.swapchain = Some(swapchain);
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
            self.pipeline.render_pass,
        )?);
        self.image_pipeline_format = VK_FORMAT_R8G8B8A8_UNORM;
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
        }
        let pipe = GpuImagePipeline::create(&self.ctx, render_pass)?;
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

        // Descriptor set for the texture.
        let set = {
            let pipe = self.image_pipeline.as_ref().expect("created in new");
            let alloc_info = VkDescriptorSetAllocateInfo {
                s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO,
                p_next: std::ptr::null(),
                descriptor_pool: self.descriptor_pool,
                descriptor_set_count: 1,
                p_set_layouts: &pipe.set_layout,
            };
            let mut set: VkDescriptorSet = VK_NULL_HANDLE;
            let allocate = self.ctx.lib.dev(
                &self.ctx.lib.allocate_descriptor_sets,
                "vkAllocateDescriptorSets",
            )?;
            // SAFETY: pool/layout from this backend.
            unsafe {
                check(
                    allocate(self.ctx.device, &alloc_info, &mut set),
                    "vkAllocateDescriptorSets",
                )?;
            }
            let image_info = VkDescriptorImageInfo {
                sampler: self.sampler,
                image_view: gpu_image.view,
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
            set
        };
        self.texture_cache.insert(
            key,
            GpuTexture {
                image: gpu_image,
                set,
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

    fn execute_inner(&mut self, commands: &[DrawCommand<'_>]) -> GpuResult<()> {
        if self.swapchain.is_some() {
            return self.execute_present(commands);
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
            self.prepare_vertices(commands)?;
            self.stats.prep_duration = prep_started.elapsed();
            let record_started = Instant::now();
            self.commands.begin(&self.ctx)?;
            let cmd = self.commands.buffer;
            self.record_scene(
                commands,
                cmd,
                self.pipeline.render_pass,
                self.framebuffer,
                self.pipeline.pipeline,
                self.query_pool,
            )?;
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
    fn prepare_vertices(&mut self, commands: &[DrawCommand<'_>]) -> GpuResult<()> {
        self.stats.batches = 0;
        self.frame_no += 1;
        self.process_retired_textures();
        let mut quads = 0usize;
        let mut image_quads = 0usize;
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
                _ => {}
            }
        }
        self.ensure_vertex_capacity(quads * 4 * RECT_VERTEX_BYTES + RECT_VERTEX_BYTES)?;
        self.ensure_index_capacity(quads * 24 + 24)?;
        self.ensure_image_capacity(image_quads * 4 * 48 + 48, image_quads * 24 + 24)?;
        self.vertices.clear();
        self.indices.clear();
        self.image_vertices.clear();
        self.image_indices.clear();
        self.prepare_textures(commands)?;
        Ok(())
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
        render_pass: VkRenderPass,
        framebuffer: VkFramebuffer,
        pipeline_handle: VkPipeline,
        query_pool: VkQueryPool,
    ) -> GpuResult<()> {
        // SAFETY: cmd is in recording state (caller began it);
        // handles belong to this backend's context.
        unsafe {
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
            let mut image_bound = false;
            let (image_pipeline_handle, image_layout) = self
                .image_pipeline
                .as_ref()
                .map_or((VK_NULL_HANDLE, VK_NULL_HANDLE), |pipe| {
                    (pipe.pipeline, pipe.layout)
                });

            macro_rules! ensure_pass {
                () => {
                    if !started {
                        let clear = VkClearValue {
                            color: VkClearColorValueF32 {
                                float32: color_to_f32(clear_color),
                            },
                        };
                        let begin_info = VkRenderPassBeginInfo {
                            s_type: VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO,
                            p_next: std::ptr::null(),
                            render_pass,
                            framebuffer,
                            render_area: VkRect2D {
                                offset: VkOffset2D { x: 0, y: 0 },
                                extent: VkExtent2D {
                                    width: self.physical.0 as u32,
                                    height: self.physical.1 as u32,
                                },
                            },
                            clear_value_count: 1,
                            p_clear_values: &clear,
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
                            pipeline_handle,
                        );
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
                        let index_buffer = self
                            .index_buffer
                            .as_ref()
                            .expect("index buffer created in new")
                            .buffer;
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
                    }
                };
            }

            // Rect batching: consecutive rects sharing a
            // scissor collapse into one indexed draw; order is
            // strictly preserved (flush on scissor change).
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
                    ensure_pass!();
                    if image_bound {
                        flush_batch!();
                        self.ctx
                            .lib
                            .dev(&self.ctx.lib.cmd_bind_pipeline, "vkCmdBindPipeline")?(
                            cmd,
                            VK_PIPELINE_BIND_POINT_GRAPHICS,
                            pipeline_handle,
                        );
                        image_bound = false;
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

            for command in commands {
                match command {
                    DrawCommand::Clear(color) => {
                        clear_color = *color;
                        if started {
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
                    DrawCommand::PushClip(clip) => self.clip_stack.push(*clip),
                    DrawCommand::PushTransformedClip { rect, transform } => {
                        self.unsupported("TransformedClip");
                        let bounds = transform.map_rect(*rect);
                        self.clip_stack.push(Clip {
                            left: bounds.x.floor().max(0.0) as usize,
                            top: bounds.y.floor().max(0.0) as usize,
                            right: bounds.right().ceil().max(0.0) as usize,
                            bottom: bounds.bottom().ceil().max(0.0) as usize,
                        });
                    }
                    DrawCommand::PopClip => {
                        self.clip_stack.pop();
                    }
                    DrawCommand::DrawShadow { .. } => self.unsupported("DrawShadow"),
                    DrawCommand::DrawImage {
                        image,
                        rect,
                        opacity,
                    } => {
                        flush_batch!();
                        ensure_pass!();
                        if !image_pipeline_handle.is_null() {
                            let key = texture_key(image);
                            match self.texture_cache.peek_set(&key) {
                                Some(set) => {
                                    if !image_bound {
                                        self.ctx.lib.dev(
                                            &self.ctx.lib.cmd_bind_pipeline,
                                            "vkCmdBindPipeline",
                                        )?(
                                            cmd,
                                            VK_PIPELINE_BIND_POINT_GRAPHICS,
                                            image_pipeline_handle,
                                        );
                                        image_bound = true;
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
                                None => self.unsupported("DrawImage"),
                            }
                        } else {
                            self.unsupported("DrawImage");
                        }
                    }
                    DrawCommand::DrawText { .. } => self.unsupported("DrawText"),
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
                            None => self.unsupported("DrawPath"),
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
            ensure_pass!();
            debug_assert!(started, "render pass begun before ending it");
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_end_render_pass, "vkCmdEndRenderPass")?(cmd);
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
    fn execute_present(&mut self, commands: &[DrawCommand<'_>]) -> GpuResult<()> {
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
            self.prepare_vertices(commands)?;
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
            let (render_pass, framebuffer, pipeline_handle) = {
                let sc = self.swapchain.as_ref().expect("present path");
                let fb = sc.framebuffers[image_index as usize];
                let (rp, pipe) = self.present_targets();
                (rp, fb, pipe)
            };
            let slot_pool = self.frame_slots[slot_idx].query_pool;
            self.record_scene(
                commands,
                cmd,
                render_pass,
                framebuffer,
                pipeline_handle,
                slot_pool,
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
        let render_pass = self.present_render_pass();
        let desired = (self.physical.0 as u32, self.physical.1 as u32);
        match self.swapchain.as_mut() {
            Some(sc) => sc.recreate(&self.ctx, render_pass, desired),
            None => Ok(()),
        }?;
        self.swapchain_dirty = false;
        Ok(())
    }

    fn present_render_pass(&self) -> VkRenderPass {
        self.present_pipeline
            .as_ref()
            .map_or(self.pipeline.render_pass, |pipe| pipe.render_pass)
    }

    fn present_pipeline_handle(&self) -> VkPipeline {
        self.present_pipeline
            .as_ref()
            .map_or(self.pipeline.pipeline, |pipe| pipe.pipeline)
    }

    fn present_targets(&self) -> (VkRenderPass, VkPipeline) {
        (self.present_render_pass(), self.present_pipeline_handle())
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
        let sizes = [VkDescriptorPoolSize {
            ty: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            descriptor_count: 256,
        }];
        let info = VkDescriptorPoolCreateInfo {
            s_type: VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO,
            p_next: std::ptr::null(),
            flags: VK_DESCRIPTOR_POOL_CREATE_FREE_DESCRIPTOR_SET_BIT,
            max_sets: 256,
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

/// First unsupported operation in a scene (05B subset), or
/// None when the GPU backend can execute it all. Single
/// source of truth for strict-GPU rejection, diagnostics
/// and tests.
pub(crate) fn scene_unsupported_op(
    commands: &[DrawCommand<'_>],
    density: f32,
) -> Option<&'static str> {
    for command in commands {
        let unsupported = match command {
            DrawCommand::Clear(_)
            | DrawCommand::FillRoundedRect { .. }
            | DrawCommand::PushClip(_)
            | DrawCommand::PopClip => None,
            DrawCommand::DrawImage { .. } => None,
            DrawCommand::DrawText { .. } => Some("DrawText"),
            DrawCommand::DrawPath {
                path,
                transform,
                paint,
            } => {
                let ok = paint.style == crate::core::PaintStyle::Fill
                    && paint.blend_mode == crate::core::BlendMode::SourceOver
                    && gradient_stop_count(paint) <= 8
                    && path_rect_logical(path, *transform, density).is_some();
                if ok { None } else { Some("DrawPath") }
            }
            DrawCommand::DrawShadow { .. } => Some("DrawShadow"),
            DrawCommand::PushTransformedClip { .. } => Some("TransformedClip"),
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
        let scene = vec![DrawCommand::DrawPath {
            path,
            transform: crate::core::Transform2D::IDENTITY,
            paint: Paint::solid(Color(1, 2, 3)),
        }];
        assert_eq!(scene_unsupported_op(&scene, 1.0), Some("DrawPath"));
    }
}
