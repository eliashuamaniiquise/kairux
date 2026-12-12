//! GPU backdrop blur (Phase 05D, experimental like the
//! CPU path): snapshot only the region (plus filter
//! margin) from the current target, separable-blur it
//! between pooled targets, composite it back — no
//! readback, no full-frame copies for small regions.

use super::super::vulkan::ffi::*;
use super::super::vulkan::loader::GpuResult;
use super::{GpuBackend, TS_BACKDROP};

use super::super::BackdropSets;
use super::super::composition::{BackdropPlan, RecordTarget};

impl GpuBackend {
    /// Executes one backdrop-blur command on the current
    /// recording target. The caller must have ended the
    /// current pass instance (and the record rect must be
    /// set to `target`). Returns the new first-instance
    /// state of the target (false: a pass ran on it).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_backdrop(
        &mut self,
        cmd: VkCommandBuffer,
        target: &RecordTarget,
        plan: &BackdropPlan,
        sets: &BackdropSets,
        clip_depth: u32,
        parent_first: bool,
        query_pool: VkQueryPool,
    ) -> GpuResult<bool> {
        // SAFETY: cmd recording between pass instances;
        // region copy stays inside both images (clamped to
        // their intersection below).
        unsafe {
            self.ts_begin(cmd, query_pool, TS_BACKDROP);
            // Region intersection (device physical).
            let src_x0 = plan.origin_x.max(target.origin_x as i64);
            let src_y0 = plan.origin_y.max(target.origin_y as i64);
            let src_x1 = (plan.origin_x + plan.width as i64)
                .min(target.origin_x as i64 + target.width as i64);
            let src_y1 = (plan.origin_y + plan.height as i64)
                .min(target.origin_y as i64 + target.height as i64);
            if src_x1 <= src_x0 || src_y1 <= src_y0 {
                self.ts_end(cmd, query_pool);
                return Ok(parent_first);
            }
            let extent = ((src_x1 - src_x0) as u32, (src_y1 - src_y0) as u32);
            let src_off = (
                (src_x0 - target.origin_x as i64) as i32,
                (src_y0 - target.origin_y as i64) as i32,
            );
            let dst_off = (
                (src_x0 - plan.origin_x) as i32,
                (src_y0 - plan.origin_y) as i32,
            );
            // Snapshot: target -> tmp (barriers both ways).
            let snap_layout = self.target_pool.get(plan.entry).color_layout;
            if snap_layout != VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL {
                let snap_image = self.target_pool.get(plan.entry).color.image;
                self.barrier_image(
                    cmd,
                    snap_image,
                    snap_layout,
                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                    VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    0,
                    VK_ACCESS_TRANSFER_WRITE_BIT,
                )?;
                self.target_pool.get_mut(plan.entry).color_layout =
                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;
            }
            if target.final_layout != VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL {
                self.barrier_image(
                    cmd,
                    target.color_image,
                    target.final_layout,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    0,
                    VK_ACCESS_TRANSFER_READ_BIT,
                )?;
            }
            // Determinism (06C.0): texels of the snapshot
            // outside the copied intersection (region
            // clipped by target/clip edges) must be
            // defined — clear the whole snapshot to
            // transparent first, so blur samples there
            // never read stale pooled contents.
            {
                let snap_image = self.target_pool.get(plan.entry).color.image;
                let clear_color = VkClearColorValue {
                    float32: [0.0, 0.0, 0.0, 0.0],
                };
                let range = VkImageSubresourceRange {
                    aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                };
                self.ctx
                    .lib
                    .dev(&self.ctx.lib.cmd_clear_color_image, "vkCmdClearColorImage")?(
                    cmd,
                    snap_image,
                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                    &clear_color,
                    1,
                    &range,
                );
            }
            self.copy_image_region(
                cmd,
                target.color_image,
                self.target_pool.get(plan.entry).color.image,
                src_off,
                dst_off,
                extent,
            )?;
            // The snapshot now must transition to sampled
            // layout before blur reads it. (Previously the
            // tracked layout was set without emitting this
            // barrier — caught by validation VUID-...-00344.)
            {
                let snap_image = self.target_pool.get(plan.entry).color.image;
                self.barrier_image(
                    cmd,
                    snap_image,
                    VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                    VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                    VK_ACCESS_TRANSFER_WRITE_BIT,
                    VK_ACCESS_SHADER_READ_BIT,
                )?;
            }
            self.target_pool.get_mut(plan.entry).color_layout =
                VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
            if target.final_layout != VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL {
                self.barrier_image(
                    cmd,
                    target.color_image,
                    VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                    target.final_layout,
                    VK_PIPELINE_STAGE_TRANSFER_BIT,
                    VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                    VK_ACCESS_TRANSFER_READ_BIT,
                    VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                )?;
            }
            // Blur the snapshot in place (snap <-> tmp2).
            self.blur_passes(
                cmd,
                plan.entry,
                plan.tmp2,
                sets.set_snap_blur,
                sets.set_tmp_blur,
                plan.sigma_phys,
            )?;
            self.ensure_entry_sampled(cmd, plan.entry)?;
            // Composite back over the region (SourceOver with
            // the command opacity, stencil-tested under a
            // transformed clip like other draws).
            let (rp, fb) = if parent_first {
                (target.rp_clear, target.fb_clear)
            } else {
                (target.rp_load, target.fb_load)
            };
            let clear = if parent_first {
                Some(if target.is_layer {
                    [0.0; 4]
                } else {
                    super::super::color_to_f32(self.background)
                })
            } else {
                None
            };
            self.begin_pass_raw(cmd, rp, fb, target.width, target.height, clear)?;
            let stencil = clip_depth > 0;
            let pipe = if stencil {
                self.composite_stencil_pipeline.as_ref()
            } else {
                self.composite_pipeline.as_ref()
            }
            .expect("created in new");
            self.bind_pipeline_only(cmd, pipe.pipeline)?;
            if stencil {
                self.ctx.lib.dev(
                    &self.ctx.lib.cmd_set_stencil_reference,
                    "vkCmdSetStencilReference",
                )?(cmd, VK_STENCIL_FACE_FRONT_AND_BACK_BIT, clip_depth);
            }
            let set = if stencil {
                sets.set_snap_composite_stencil
            } else {
                sets.set_snap_composite
            };
            self.bind_set_only(cmd, pipe.layout, set)?;
            self.bind_effect_buffers(cmd)?;
            let scissor = self.effective_scissor();
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_set_scissor, "vkCmdSetScissor")?(
                cmd, 0, 1, &scissor
            );
            // Quad = snapshot region in target space; UVs
            // address the intersection inside the snapshot.
            let ndc = Self::dev_rect_ndc(
                target,
                src_x0 as f32,
                src_y0 as f32,
                extent.0 as f32,
                extent.1 as f32,
            );
            let (snap_w, snap_h) = {
                let e = self.target_pool.get(plan.entry);
                (e.width.max(1) as f32, e.height.max(1) as f32)
            };
            let uv0 = (dst_off.0 as f32 / snap_w, dst_off.1 as f32 / snap_h);
            let uv1 = (
                (dst_off.0 as u32 + extent.0) as f32 / snap_w,
                (dst_off.1 as u32 + extent.1) as f32 / snap_h,
            );
            let uv = [
                (uv0.0, uv0.1),
                (uv1.0, uv0.1),
                (uv1.0, uv1.1),
                (uv0.0, uv1.1),
            ];
            let first = self.append_effect_quad(
                ndc,
                uv,
                Self::ZERO_LOGICAL,
                [f32::from(plan.opacity) / 255.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
            );
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            self.stats.draw_calls += 1;
            self.stats.effect_passes += 3;
            self.stats.pixels_processed += (plan.width as u64) * (plan.height as u64) * 3;
            self.ts_end(cmd, query_pool);
            Ok(false)
        }
    }

    /// Region copy between two color images (both in
    /// transfer layouts at call time).
    pub(crate) fn copy_image_region(
        &self,
        cmd: VkCommandBuffer,
        src: VkImage,
        dst: VkImage,
        src_off: (i32, i32),
        dst_off: (i32, i32),
        extent: (u32, u32),
    ) -> GpuResult<()> {
        // SAFETY: cmd recording; images sized for the offsets.
        unsafe {
            let layers = VkImageSubresourceLayers {
                aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            };
            let copy = VkImageCopy {
                src_subresource: layers,
                src_offset: VkOffset3D {
                    x: src_off.0,
                    y: src_off.1,
                    z: 0,
                },
                dst_subresource: layers,
                dst_offset: VkOffset3D {
                    x: dst_off.0,
                    y: dst_off.1,
                    z: 0,
                },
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
}
