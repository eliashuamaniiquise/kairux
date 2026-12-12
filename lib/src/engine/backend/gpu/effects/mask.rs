//! Opacity-mask application at layer end (Phase 05D).
//!
//! Gradient masks evaluate analytically in the fragment
//! shader (device logical space, like
//! `MaskEntry::Gradient` on CPU); path masks sample the
//! CPU-rasterized coverage texture (the documented hybrid
//! part from 05C) — the multiplication itself is fully
//! on GPU, once per pixel, in premultiplied space.

use super::super::vulkan::ffi::*;
use super::super::vulkan::loader::GpuResult;
use super::{GpuBackend, TS_MASK};

use super::super::composition::LayerPlan;
use super::super::{LayerSets, PreparedMask, PreparedScene};

impl GpuBackend {
    /// Applies the plan's captured opacity mask to the
    /// layer surface `cur_entry`, writing into `mask_tmp`.
    /// Returns the mask_tmp entry index.
    pub(crate) fn run_mask_pass(
        &mut self,
        cmd: VkCommandBuffer,
        query_pool: VkQueryPool,
        plan: &LayerPlan,
        cur_entry: usize,
        sets: &LayerSets,
        prepared: Option<&PreparedScene>,
    ) -> GpuResult<usize> {
        let Some(mask_tmp) = plan.mask_tmp else {
            return Ok(cur_entry);
        };
        let Some(mask_cmd) = plan.mask_cmd else {
            return Ok(cur_entry);
        };
        let Some(mask) = prepared
            .and_then(|scene| scene.opacity_masks.get(mask_cmd))
            .and_then(|m| m.as_ref())
        else {
            return Ok(cur_entry);
        };
        self.ts_begin(cmd, query_pool, TS_MASK);
        self.ensure_entry_sampled(cmd, cur_entry)?;
        let (rp, fb, w, h) = {
            let e = self.target_pool.get(mask_tmp);
            (e.rp_clear, e.fb_clear, e.width, e.height)
        };
        match mask {
            PreparedMask::Gradient(paint) => {
                // Render area = plan rect (the vector quad
                // is built in plan space; the bucketed entry
                // may be larger — see sub-rect targets).
                self.begin_pass_raw(cmd, rp, fb, plan.width, plan.height, Some([0.0; 4]))?;
                let pipe = self.mask_grad_pipeline.as_ref().expect("created in new");
                self.bind_pipeline_only(cmd, pipe.pipeline)?;
                self.bind_set_only(cmd, pipe.layout, sets.set_cur_mask_grad)?;
                // Vector-layout quad over the layer rect in
                // tmp-local space (uv full; logical coords
                // stay device-logical for the gradient).
                let vertex_buffer = self
                    .vector_vertex_buffer
                    .as_ref()
                    .expect("capacity ensured")
                    .buffer;
                let zero_offset: VkDeviceSize = 0;
                // SAFETY: cmd recording; buffers owned here.
                unsafe {
                    self.ctx.lib.dev(
                        &self.ctx.lib.cmd_bind_vertex_buffers,
                        "vkCmdBindVertexBuffers",
                    )?(cmd, 0, 1, &vertex_buffer, &zero_offset);
                    let index_buffer = self
                        .vector_index_buffer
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
                }
                let grad = super::super::pack_gradient(paint, crate::core::Transform2D::IDENTITY)
                    .expect("gradient mask pack (compat checked)");
                let saved = (
                    self.rec_origin_x,
                    self.rec_origin_y,
                    self.rec_width,
                    self.rec_height,
                );
                self.rec_origin_x = plan.origin_x as i32;
                self.rec_origin_y = plan.origin_y as i32;
                self.rec_width = plan.width.max(1);
                self.rec_height = plan.height.max(1);
                let pp = super::super::PreparedPath {
                    set: VK_NULL_HANDLE,
                    set_stencil: VK_NULL_HANDLE,
                    set_blend: VK_NULL_HANDLE,
                    set_blend_stencil: VK_NULL_HANDLE,
                    view: VK_NULL_HANDLE,
                    x: plan.origin_x as u32,
                    y: plan.origin_y as u32,
                    w: plan.width,
                    h: plan.height,
                };
                let first = self.append_vector_quad(&pp, &grad);
                // Sub-rect (06C.3): scale the quad UVs to the
                // plan sub-rectangle of the bucketed entry.
                {
                    let (su, sv) = (
                        plan.width as f32 / w.max(1) as f32,
                        plan.height as f32 / h.max(1) as f32,
                    );
                    if su != 1.0 || sv != 1.0 {
                        // append_vector_quad returns the first
                        // *index* (6 per quad, 4 vertices).
                        let vbase = (first as usize / 6) * 4;
                        for v in 0..4usize {
                            let base = (vbase + v) * 56;
                            self.vector_vertices[base + 4] *= su;
                            self.vector_vertices[base + 5] *= sv;
                        }
                    }
                }
                self.rec_origin_x = saved.0;
                self.rec_origin_y = saved.1;
                self.rec_width = saved.2;
                self.rec_height = saved.3;
                self.draw_quad(cmd, first)?;
                self.end_pass_raw(cmd)?;
            }
            PreparedMask::Raster(pp) => {
                // Render area = plan rect: v_logical must
                // interpolate over the plan area, not the
                // bucketed entry (sub-rect targets, 06C).
                self.begin_pass_raw(cmd, rp, fb, plan.width, plan.height, Some([0.0; 4]))?;
                let pipe = self.mask_raster_pipeline.as_ref().expect("created in new");
                self.bind_pipeline_only(cmd, pipe.pipeline)?;
                self.bind_set_only(cmd, pipe.layout, sets.set_cur_mask_raster)?;
                self.bind_effect_buffers(cmd)?;
                let density = self.density;
                let logical = [
                    (
                        plan.origin_x as f32 / density,
                        plan.origin_y as f32 / density,
                    ),
                    (
                        (plan.origin_x + plan.width as i64) as f32 / density,
                        plan.origin_y as f32 / density,
                    ),
                    (
                        (plan.origin_x + plan.width as i64) as f32 / density,
                        (plan.origin_y + plan.height as i64) as f32 / density,
                    ),
                    (
                        plan.origin_x as f32 / density,
                        (plan.origin_y + plan.height as i64) as f32 / density,
                    ),
                ];
                let first = self.append_effect_quad(
                    Self::FULL_NDC,
                    Self::sub_uv(plan.width, plan.height, w, h),
                    logical,
                    [density, 0.0, 0.0, 0.0],
                    [pp.x as f32, pp.y as f32, pp.w as f32, pp.h as f32],
                    [0.0; 4],
                );
                self.draw_quad(cmd, first)?;
                self.end_pass_raw(cmd)?;
            }
        }
        self.track_entry_pass_end(mask_tmp);
        self.stats.effect_passes += 1;
        self.stats.pixels_processed += (plan.width as u64) * (plan.height as u64);
        self.ts_end(cmd, query_pool);
        Ok(mask_tmp)
    }
}
