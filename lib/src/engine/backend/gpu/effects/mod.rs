//! GPU effect passes (Phase 05D): separable blur,
//! drop shadows, opacity masks, backdrop blur and layer
//! compositing. All passes render between pooled render
//! targets (never read back to CPU in the present path);
//! synchronization is explicit per-resource (tracked
//! image layouts + render-pass dependencies), with no
//! device-wide waits in the steady state.

pub(super) mod backdrop;
pub(super) mod blur;
pub(super) mod composite;
pub(super) mod mask;
pub(super) mod shadow;

use super::GpuBackend;
use super::vulkan::ffi::*;
use super::vulkan::loader::GpuResult;

/// Timestamp categories (stats buckets).
pub(super) const TS_BLUR: u8 = 0;
pub(super) const TS_SHADOW: u8 = 1;
pub(super) const TS_MASK: u8 = 2;
pub(super) const TS_BACKDROP: u8 = 3;
pub(super) const TS_COMPOSITE: u8 = 4;

impl GpuBackend {
    /// Begins a render pass on a pooled target with the
    /// given framebuffer; when `clear` is Some, the color
    /// attachment clears to it (depth/stencil clear to 0).
    /// Viewport = target size, scissor = full target.
    pub(crate) fn begin_pass_raw(
        &self,
        cmd: VkCommandBuffer,
        rp: VkRenderPass,
        fb: VkFramebuffer,
        width: u32,
        height: u32,
        clear: Option<[f32; 4]>,
    ) -> GpuResult<()> {
        // SAFETY: cmd recording; handles owned by this backend.
        unsafe {
            let clear_vals = [
                VkClearValue {
                    color: VkClearColorValueF32 {
                        float32: clear.unwrap_or([0.0; 4]),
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
                    extent: VkExtent2D { width, height },
                },
                clear_value_count: if clear.is_some() { 2 } else { 0 },
                p_clear_values: if clear.is_some() {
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
            let viewport = VkViewport {
                x: 0.0,
                y: 0.0,
                width: width as f32,
                height: height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_set_viewport, "vkCmdSetViewport")?(
                cmd, 0, 1, &viewport
            );
            let scissor = VkRect2D {
                offset: VkOffset2D { x: 0, y: 0 },
                extent: VkExtent2D { width, height },
            };
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_set_scissor, "vkCmdSetScissor")?(
                cmd, 0, 1, &scissor
            );
            Ok(())
        }
    }

    pub(crate) fn end_pass_raw(&self, cmd: VkCommandBuffer) -> GpuResult<()> {
        // SAFETY: a render pass is active on cmd.
        unsafe {
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_end_render_pass, "vkCmdEndRenderPass")?(cmd);
            Ok(())
        }
    }

    /// Appends an effect quad (18-float layout) and
    /// returns its first index.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn append_effect_quad(
        &mut self,
        ndc: [(f32, f32); 4],
        uv: [(f32, f32); 4],
        logical: [(f32, f32); 4],
        params0: [f32; 4],
        params1: [f32; 4],
        tint: [f32; 4],
    ) -> u32 {
        let base = (self.effect_vertices.len() / 18) as u32;
        let first_index = self.effect_indices.len() as u32;
        for i in 0..4 {
            self.effect_vertices.extend_from_slice(&[
                ndc[i].0,
                ndc[i].1,
                uv[i].0,
                uv[i].1,
                logical[i].0,
                logical[i].1,
            ]);
            self.effect_vertices.extend_from_slice(&params0);
            self.effect_vertices.extend_from_slice(&params1);
            self.effect_vertices.extend_from_slice(&tint);
        }
        self.effect_indices.extend_from_slice(&[
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
        ]);
        first_index
    }

    pub(crate) fn bind_effect_buffers(&self, cmd: VkCommandBuffer) -> GpuResult<()> {
        // SAFETY: cmd recording; buffers owned by backend.
        unsafe {
            let vertex_buffer = self
                .effect_vertex_buffer
                .as_ref()
                .expect("capacity ensured")
                .buffer;
            let zero_offset: VkDeviceSize = 0;
            self.ctx.lib.dev(
                &self.ctx.lib.cmd_bind_vertex_buffers,
                "vkCmdBindVertexBuffers",
            )?(cmd, 0, 1, &vertex_buffer, &zero_offset);
            let index_buffer = self
                .effect_index_buffer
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
            Ok(())
        }
    }

    pub(crate) fn bind_pipeline_only(
        &self,
        cmd: VkCommandBuffer,
        pipeline: VkPipeline,
    ) -> GpuResult<()> {
        // SAFETY: cmd recording; pipeline owned by backend.
        unsafe {
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_bind_pipeline, "vkCmdBindPipeline")?(
                cmd,
                VK_PIPELINE_BIND_POINT_GRAPHICS,
                pipeline,
            );
            Ok(())
        }
    }

    pub(crate) fn bind_set_only(
        &self,
        cmd: VkCommandBuffer,
        layout: VkPipelineLayout,
        set: VkDescriptorSet,
    ) -> GpuResult<()> {
        // SAFETY: cmd recording; set/layout from this backend.
        unsafe {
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
            Ok(())
        }
    }

    pub(crate) fn draw_quad(&self, cmd: VkCommandBuffer, first_index: u32) -> GpuResult<()> {
        // SAFETY: cmd recording inside a render pass.
        unsafe {
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_draw_indexed, "vkCmdDrawIndexed")?(
                cmd,
                6,
                1,
                first_index,
                0,
                0,
            );
            Ok(())
        }
    }

    /// Transitions a pooled target's color image to
    /// SHADER_READ_ONLY_OPTIMAL for sampling (tracked).
    pub(crate) fn ensure_entry_sampled(
        &mut self,
        cmd: VkCommandBuffer,
        entry_idx: usize,
    ) -> GpuResult<()> {
        let (image, layout) = {
            let entry = self.target_pool.get(entry_idx);
            (entry.color.image, entry.color_layout)
        };
        if layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL {
            return Ok(());
        }
        self.barrier_image(
            cmd,
            image,
            layout,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_TRANSFER_BIT,
            VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
            VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT | VK_ACCESS_TRANSFER_WRITE_BIT,
            VK_ACCESS_SHADER_READ_BIT,
        )?;
        self.target_pool.get_mut(entry_idx).color_layout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
        Ok(())
    }

    /// Marks a pooled target's tracked layout after a
    /// pass instance ended on it (pool passes end in
    /// TRANSFER_SRC).
    pub(crate) fn track_entry_pass_end(&mut self, entry_idx: usize) {
        let entry = self.target_pool.get_mut(entry_idx);
        entry.color_layout = entry.final_layout;
    }

    /// NDC corners of a device-physical rect inside a
    /// recording target (TL, TR, BR, BL).
    pub(crate) fn dev_rect_ndc(
        target: &super::composition::RecordTarget,
        dev_x: f32,
        dev_y: f32,
        dev_w: f32,
        dev_h: f32,
    ) -> [(f32, f32); 4] {
        let to_ndc = |x: f32, y: f32| {
            (
                (x - target.origin_x as f32) / target.width.max(1) as f32 * 2.0 - 1.0,
                (y - target.origin_y as f32) / target.height.max(1) as f32 * 2.0 - 1.0,
            )
        };
        [
            to_ndc(dev_x, dev_y),
            to_ndc(dev_x + dev_w, dev_y),
            to_ndc(dev_x + dev_w, dev_y + dev_h),
            to_ndc(dev_x, dev_y + dev_h),
        ]
    }

    /// Full-target quad constants.
    pub(super) const FULL_NDC: [(f32, f32); 4] =
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    pub(super) const FULL_UV: [(f32, f32); 4] = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];

    /// UV rect for content occupying the top-left
    /// sub-rectangle (plan_w x plan_h) of a bucketed
    /// entry allocation (06C.3 sub-rect targets).
    pub(crate) fn sub_uv(plan_w: u32, plan_h: u32, entry_w: u32, entry_h: u32) -> [(f32, f32); 4] {
        let su = plan_w as f32 / entry_w.max(1) as f32;
        let sv = plan_h as f32 / entry_h.max(1) as f32;
        [(0.0, 0.0), (su, 0.0), (su, sv), (0.0, sv)]
    }
    pub(super) const ZERO_LOGICAL: [(f32, f32); 4] = [(0.0, 0.0); 4];
}
