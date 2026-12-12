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

pub(super) mod vulkan;

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::Color;
use crate::core::Rect;
use crate::typography::{FontManager, FontManagerError};

use self::vulkan::commands::CommandResources;
use self::vulkan::ffi::*;
use self::vulkan::instance::VulkanContext;
use self::vulkan::loader::{GpuError, GpuResult};
use self::vulkan::memory::{GpuBuffer, GpuImage};
use self::vulkan::pipeline::{GpuPipeline, create_framebuffer};
use super::super::commands::DrawCommand;
use super::super::frame::GpuInfo;
use super::super::surface::{Clip, Surface};
use super::RenderBackend;

/// Initial vertex buffer capacity (bytes); grows on demand
/// between frames (previous submission already waited).
const INITIAL_VERTEX_BYTES: usize = 1024 * 1024;

#[derive(Default)]
struct GpuStats {
    draw_calls: usize,
    memory_bytes: usize,
    unsupported: Vec<(&'static str, u64)>,
    unsupported_count: u64,
    submit_duration: Duration,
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
    logical: (usize, usize),
    physical: (usize, usize),
    density: f32,
    background: Color,
    mirror: Vec<Color>,
    clip_stack: Vec<Clip>,
    stats: GpuStats,
    last_raster_duration: Duration,
    vertices: Vec<f32>,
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
        let pipeline = GpuPipeline::create(&ctx)?;
        let physical = (
            crate::engine::surface::physical_dimension(logical_width, density)
                .unwrap_or(logical_width),
            crate::engine::surface::physical_dimension(logical_height, density)
                .unwrap_or(logical_height),
        );
        let commands = CommandResources::create(&ctx)?;
        let index_buffer = GpuBuffer::create(
            &ctx,
            12,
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
            logical: (logical_width, logical_height),
            physical,
            density,
            background,
            mirror: Vec::new(),
            clip_stack: Vec::new(),
            stats: GpuStats::default(),
            last_raster_duration: Duration::ZERO,
            vertices: Vec::new(),
            ctx,
        };
        backend.write_indices()?;
        backend.create_target(physical)?;
        backend.ensure_vertex_capacity(INITIAL_VERTEX_BYTES)?;
        Ok(backend)
    }

    fn write_indices(&mut self) -> GpuResult<()> {
        // SAFETY: index buffer is host-visible/coherent.
        unsafe {
            let indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
            let buffer = self.index_buffer.as_mut().expect("created in new");
            let mapped = buffer.map(&self.ctx)?;
            std::ptr::copy_nonoverlapping(
                indices.as_ptr().cast::<u8>(),
                mapped,
                std::mem::size_of_val(&indices),
            );
            buffer.unmap(&self.ctx);
            Ok(())
        }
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
            VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT,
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
        ]
        .into_iter()
        .flatten()
        {
            bytes += buffer.size as usize;
        }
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
            errors: self.stats.errors,
            last_error: self.stats.last_error.clone(),
        }
    }

    fn resize_with_density(&mut self, width: usize, height: usize, density: f32) -> io::Result<()> {
        self.idle();
        self.logical = (width, height);
        self.density = density;
        let physical = (
            crate::engine::surface::physical_dimension(width, density).unwrap_or(width),
            crate::engine::surface::physical_dimension(height, density).unwrap_or(height),
        );
        self.create_target(physical).map_err(io::Error::from)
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
            .map_err(io::Error::from)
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
        Some(&self.mirror)
    }

    fn write_ppm(&self, output: &mut dyn Write) -> io::Result<()> {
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
        // SAFETY (whole fn): handles come from this backend's
        // own context; recording only happens between
        // begin/submit with the fence waited on beforehand;
        // buffer growth happens before recording (pre-scan).
        unsafe {
            self.commands.wait_previous(&self.ctx)?;
            // Upper-bound vertex need: every Clear (fullscreen
            // fallback) and FillRoundedRect emits one quad.
            let quads = commands
                .iter()
                .filter(|command| {
                    matches!(
                        command,
                        DrawCommand::Clear(_) | DrawCommand::FillRoundedRect { .. }
                    )
                })
                .count();
            self.ensure_vertex_capacity(quads * 4 * 68 + 68)?;
            self.vertices.clear();
            self.commands.begin(&self.ctx)?;

            let cmd = self.commands.buffer;
            let mut clear_color = self.background;
            let mut started = false;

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
                            render_pass: self.pipeline.render_pass,
                            framebuffer: self.framebuffer,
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
                            self.pipeline.pipeline,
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
                            VK_INDEX_TYPE_UINT16,
                        );
                        started = true;
                    }
                };
            }

            for command in commands {
                match command {
                    DrawCommand::Clear(color) => {
                        clear_color = *color;
                        if started {
                            self.draw_quad(
                                cmd,
                                Rect::new(0.0, 0.0, self.logical.0 as f32, self.logical.1 as f32),
                                *color,
                                *color,
                                0.0,
                            )?;
                        }
                    }
                    DrawCommand::FillRoundedRect { rect, top, bottom } => {
                        ensure_pass!();
                        let logical = Rect::new(
                            rect.x as f32,
                            rect.y as f32,
                            rect.width as f32,
                            rect.height as f32,
                        );
                        self.draw_quad(cmd, logical, *top, *bottom, rect.radius as f32)?;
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
                    DrawCommand::DrawImage { .. } => self.unsupported("DrawImage"),
                    DrawCommand::DrawText { .. } => self.unsupported("DrawText"),
                    DrawCommand::DrawPath { .. } => self.unsupported("DrawPath"),
                    DrawCommand::BeginLayer { .. } => self.unsupported("BeginLayer"),
                    DrawCommand::EndLayer => self.unsupported("EndLayer"),
                    DrawCommand::DrawBackdropBlur { .. } => self.unsupported("DrawBackdropBlur"),
                    DrawCommand::PushOpacityMask(_) => self.unsupported("PushOpacityMask"),
                    DrawCommand::PopOpacityMask => self.unsupported("PopOpacityMask"),
                }
            }
            ensure_pass!();
            debug_assert!(started, "render pass begun before ending it");
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_end_render_pass, "vkCmdEndRenderPass")?(cmd);

            // Upload vertices (host-coherent: map+copy is the
            // whole transfer, no flush needed by construction).
            if !self.vertices.is_empty() {
                let buffer = self.vertex_buffer.as_mut().expect("capacity ensured");
                let mapped = buffer.map(&self.ctx)?;
                std::ptr::copy_nonoverlapping(
                    self.vertices.as_ptr().cast::<u8>(),
                    mapped,
                    self.vertices.len() * 4,
                );
                buffer.unmap(&self.ctx);
            }
            let submit_started = Instant::now();
            self.commands.submit(&self.ctx)?;
            self.stats.submit_duration = submit_started.elapsed();
            Ok(())
        }
    }

    /// Records one SDF rect quad (logical coords) + draw.
    /// Caller must have begun the render pass.
    fn draw_quad(
        &mut self,
        cmd: VkCommandBuffer,
        rect: Rect,
        top: Color,
        bottom: Color,
        radius: f32,
    ) -> GpuResult<()> {
        // SAFETY: pass begun by caller; buffer sized by the
        // pre-scan upper bound (4 verts * 68 bytes per quad).
        unsafe {
            let lib = &self.ctx.lib;
            let byte_offset = (self.vertices.len() * 4) as VkDeviceSize;
            let (x, y) = (rect.x, rect.y);
            let (x1, y1) = (rect.x + rect.width, rect.y + rect.height);
            let phys_w = self.physical.0.max(1) as f32;
            let phys_h = self.physical.1.max(1) as f32;
            let ndc = |px: f32, py: f32| [px / phys_w * 2.0 - 1.0, py / phys_h * 2.0 - 1.0];
            let (top_c, bottom_c) = (color_to_f32(top), color_to_f32(bottom));
            for (px, py) in [(x, y), (x1, y), (x1, y1), (x, y1)] {
                let [nx, ny] = ndc(px, py);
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
                    top_c[0],
                    top_c[1],
                    top_c[2],
                    top_c[3],
                    bottom_c[0],
                    bottom_c[1],
                    bottom_c[2],
                    bottom_c[3],
                ]);
            }
            let scissor = self.effective_scissor();
            lib.dev(&lib.cmd_set_scissor, "vkCmdSetScissor")?(cmd, 0, 1, &scissor);
            let vertex_buffer = self
                .vertex_buffer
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
            lib.dev(&lib.cmd_draw_indexed, "vkCmdDrawIndexed")?(cmd, 6, 1, 0, 0, 0);
            self.stats.draw_calls += 1;
            Ok(())
        }
    }

    /// Explicit readback (finish_frame): fence-wait the render
    /// submission, copy image -> host buffer, map into the
    /// CPU mirror used by `pixels()`/PPM. This is the only
    /// GPU->CPU traffic; native presentation (05E) removes it
    /// from the normal path.
    fn readback(&mut self) -> GpuResult<()> {
        if self.color_image.is_none() || self.physical.0 == 0 || self.physical.1 == 0 {
            return Ok(());
        }
        // SAFETY: same invariants as execute_inner; the copy
        // source layout is the renderpass final layout.
        unsafe {
            self.commands.wait_previous(&self.ctx)?;
            self.commands.begin(&self.ctx)?;
            let cmd = self.commands.buffer;
            let lib = &self.ctx.lib;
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
                    width: self.physical.0 as u32,
                    height: self.physical.1 as u32,
                    depth: 1,
                },
            };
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
            let buffer = self.readback_buffer.as_mut().expect("created with target");
            let mapped = buffer.map(&self.ctx)?;
            for (index, pixel) in self.mirror.iter_mut().enumerate() {
                let offset = index * 4;
                *pixel = Color(
                    *mapped.add(offset),
                    *mapped.add(offset + 1),
                    *mapped.add(offset + 2),
                );
            }
            buffer.unmap(&self.ctx);
            Ok(())
        }
    }
}

fn color_to_f32(color: Color) -> [f32; 4] {
    [
        f32::from(color.0) / 255.0,
        f32::from(color.1) / 255.0,
        f32::from(color.2) / 255.0,
        1.0,
    ]
}
