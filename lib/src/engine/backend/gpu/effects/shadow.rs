//! Drop-shadow filtering and in-layer shadow silhouettes
//! (Phase 05D).
//!
//! Filter path (mirrors `effects::shadow::apply_drop_shadow`):
//! extract the alpha silhouette (dilate by spread, shift
//! by offset) into tmpA, separable-blur it (tmpA↔tmpB),
//! tint it into tmpC, then composite the layer content
//! over the shadow — all premultiplied, all on GPU.
//! `DrawShadow` inside layers uses the same silhouette
//! pipeline starting from a rasterized coverage mask.

use super::super::vulkan::ffi::*;
use super::super::vulkan::loader::GpuResult;
use super::{GpuBackend, TS_SHADOW};

use super::super::composition::LayerPlan;
use super::super::{LayerSets, PreparedPath};
use super::blur::sigma_physical;

impl GpuBackend {
    /// Runs the DropShadow filter for a finished layer;
    /// returns the entry holding the shadowed content.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_shadow_filter(
        &mut self,
        cmd: VkCommandBuffer,
        query_pool: VkQueryPool,
        plan: &LayerPlan,
        sets: &LayerSets,
        color: crate::core::ColorA,
        offset: crate::core::Vector,
        blur_sigma: f32,
        spread: f32,
    ) -> GpuResult<usize> {
        let (ta, tb, tc) = (
            plan.filter_tmps[0],
            plan.filter_tmps[1],
            plan.filter_tmps[2],
        );
        let density = self.density;
        self.ts_begin(cmd, query_pool, TS_SHADOW);
        // 1) Silhouette extract into tmpA (dilate + shift).
        self.ensure_entry_sampled(cmd, plan.entry)?;
        {
            let pipe = self
                .shadow_extract_pipeline
                .as_ref()
                .expect("created in new");
            let (rp, fb, w, h) = {
                let e = self.target_pool.get(ta);
                (e.rp_clear, e.fb_clear, e.width, e.height)
            };
            self.begin_pass_raw(cmd, rp, fb, w, h, Some([0.0; 4]))?;
            self.bind_pipeline_only(cmd, pipe.pipeline)?;
            self.bind_set_only(cmd, pipe.layout, sets.set_layer_extract)?;
            self.bind_effect_buffers(cmd)?;
            let spread_radius = if spread.is_finite() && spread > 0.0 {
                (spread * density).ceil().min(64.0)
            } else {
                0.0
            };
            let first = self.append_effect_quad(
                Self::FULL_NDC,
                Self::FULL_UV,
                Self::ZERO_LOGICAL,
                [
                    spread_radius,
                    (offset.x * density).round(),
                    (offset.y * density).round(),
                    1.0 / w as f32,
                ],
                [1.0 / h as f32, 0.0, 0.0, 0.0],
                [0.0; 4],
            );
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            self.track_entry_pass_end(ta);
        }
        // 2) Blur the silhouette (tmpA <-> tmpB).
        let sigma = sigma_physical(blur_sigma, density);
        self.blur_passes(cmd, ta, tb, sets.set_tmp_a_blur, sets.set_tmp_b_blur, sigma)?;
        // 3) Tint into tmpC, then layer content over it.
        self.ensure_entry_sampled(cmd, ta)?;
        {
            let tint = color.premultiplied();
            let tint4 = [
                f32::from(tint.r) / 255.0,
                f32::from(tint.g) / 255.0,
                f32::from(tint.b) / 255.0,
                f32::from(tint.a) / 255.0,
            ];
            let pipe = self.tint_pipeline.as_ref().expect("created in new");
            let (rp_clear, fb_clear, rp_load, fb_load, w, h) = {
                let e = self.target_pool.get(tc);
                (
                    e.rp_clear, e.fb_clear, e.rp_load, e.fb_load, e.width, e.height,
                )
            };
            self.begin_pass_raw(cmd, rp_clear, fb_clear, w, h, Some([0.0; 4]))?;
            self.bind_pipeline_only(cmd, pipe.pipeline)?;
            self.bind_set_only(cmd, pipe.layout, sets.set_tmp_a_tint)?;
            self.bind_effect_buffers(cmd)?;
            let first = self.append_effect_quad(
                Self::FULL_NDC,
                Self::FULL_UV,
                Self::ZERO_LOGICAL,
                [0.0; 4],
                [0.0; 4],
                tint4,
            );
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            // Layer content over the shadow (load pass).
            self.ensure_entry_sampled(cmd, plan.entry)?;
            let comp = self.composite_pipeline.as_ref().expect("created in new");
            self.begin_pass_raw(cmd, rp_load, fb_load, w, h, None)?;
            self.bind_pipeline_only(cmd, comp.pipeline)?;
            self.bind_set_only(cmd, comp.layout, sets.set_layer_composite)?;
            self.bind_effect_buffers(cmd)?;
            let first = self.append_effect_quad(
                Self::FULL_NDC,
                Self::FULL_UV,
                Self::ZERO_LOGICAL,
                [1.0, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
            );
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            self.track_entry_pass_end(tc);
        }
        self.stats.effect_passes += 4;
        self.stats.pixels_processed += (plan.width as u64) * (plan.height as u64) * 4;
        self.ts_end(cmd, query_pool);
        Ok(tc)
    }

    /// Draws a coverage mask (white silhouette) into a
    /// cleared pooled target (in-layer DrawShadow step 1).
    pub(crate) fn draw_shadow_silhouette(
        &mut self,
        cmd: VkCommandBuffer,
        tmp_entry: usize,
        pp: &PreparedPath,
    ) -> GpuResult<()> {
        // SAFETY: cmd recording; vector pipeline + sets from
        // the prepared mask cache entry.
        unsafe {
            let (rp, fb, _w, _h) = {
                let e = self.target_pool.get(tmp_entry);
                (e.rp_clear, e.fb_clear, e.width, e.height)
            };
            // Render area = mask rect (quad space), not the
            // bucketed entry extent (sub-rect targets, 06C).
            self.begin_pass_raw(cmd, rp, fb, pp.w.max(1), pp.h.max(1), Some([0.0; 4]))?;
            let pipe = self.vector_pipeline.as_ref().expect("created in new");
            self.bind_pipeline_only(cmd, pipe.pipeline)?;
            self.bind_set_only(cmd, pipe.layout, pp.set)?;
            // Vector buffers (append_vector_quad writes here).
            let vertex_buffer = self
                .vector_vertex_buffer
                .as_ref()
                .expect("capacity ensured")
                .buffer;
            let zero_offset: VkDeviceSize = 0;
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
            // Save/restore the record rect around the append
            // (the silhouette quad is in tmp-local space:
            // its NDC comes from pp geometry, so temporarily
            // frame the tmp target as the recording rect).
            let saved = (
                self.rec_origin_x,
                self.rec_origin_y,
                self.rec_width,
                self.rec_height,
            );
            self.rec_origin_x = pp.x as i32;
            self.rec_origin_y = pp.y as i32;
            self.rec_width = pp.w.max(1);
            self.rec_height = pp.h.max(1);
            let grad = super::super::pack_gradient(
                &crate::core::Paint::solid(crate::Color(255, 255, 255)),
                crate::core::Transform2D::IDENTITY,
            )
            .expect("solid pack");
            let first = self.append_vector_quad(pp, &grad);
            self.rec_origin_x = saved.0;
            self.rec_origin_y = saved.1;
            self.rec_width = saved.2;
            self.rec_height = saved.3;
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            self.track_entry_pass_end(tmp_entry);
            self.stats.draw_calls += 1;
            self.stats.vector_triangles += 2;
            Ok(())
        }
    }
}
