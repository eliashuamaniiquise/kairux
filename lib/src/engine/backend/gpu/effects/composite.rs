//! Layer-end compositing (Phase 05D): filter → mask →
//! group opacity → one blend onto the parent, mirroring
//! `CpuBackend::end_top_layer` ordering exactly.
//!
//! SourceOver uses fixed-function premultiplied blending;
//! the six other modes read the destination through the
//! snapshot/input-attachment path (same no-feedback
//! discipline as glyph text). Alpha-reducing results on
//! the opaque main surface flatten over the frame
//! background, like the CPU path.

use super::super::vulkan::ffi::*;
use super::super::vulkan::loader::GpuResult;
use super::{GpuBackend, TS_COMPOSITE};

use super::super::composition::{LayerPlan, RecordTarget};
use super::super::{LayerSets, PreparedScene};
use crate::core::{BlendMode, ImageFilter};

impl GpuBackend {
    /// Runs filter + mask, then composites the finished
    /// layer onto `parent`. Returns the parent's new
    /// `first_instance` state (false: a pass ran on it).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn end_layer_composite(
        &mut self,
        cmd: VkCommandBuffer,
        parent: &RecordTarget,
        plan: &LayerPlan,
        sets: Option<&LayerSets>,
        prepared: Option<&PreparedScene>,
        parent_clip_depth: u32,
        parent_first: bool,
        query_pool: VkQueryPool,
    ) -> GpuResult<bool> {
        if plan.entry == super::super::composition::NO_ENTRY {
            return Ok(parent_first);
        }
        let default_sets = LayerSets::default();
        let sets = sets.unwrap_or(&default_sets);
        let mut cur = plan.entry;
        // 1) Filter.
        match plan.options.filter {
            Some(ImageFilter::GaussianBlur { sigma }) => {
                let tmp = plan.filter_tmps[0];
                self.ts_begin(cmd, query_pool, super::TS_BLUR);
                self.blur_passes(
                    cmd,
                    cur,
                    tmp,
                    sets.set_layer_blur,
                    sets.set_tmp_blur,
                    super::blur::sigma_physical(sigma, self.density),
                )?;
                self.ts_end(cmd, query_pool);
            }
            Some(ImageFilter::DropShadow {
                color,
                offset,
                blur_sigma,
                spread,
            }) => {
                cur = self.run_shadow_filter(
                    cmd, query_pool, plan, sets, color, offset, blur_sigma, spread,
                )?;
            }
            None => {}
        }
        // 2) Opacity mask (captured at BeginLayer).
        if plan.mask_cmd.is_some() && plan.mask_tmp.is_some() {
            cur = self.run_mask_pass(cmd, query_pool, plan, cur, sets, prepared)?;
        }
        // 3) Composite onto the parent (group opacity applied
        //    once inside the composite/blend shaders).
        if std::env::var_os("KAIRUX_SKIP_COMPOSITE").is_some() {
            return Ok(parent_first);
        }
        self.ts_begin(cmd, query_pool, TS_COMPOSITE);
        self.ensure_entry_sampled(cmd, cur)?;
        let opacity = f32::from(plan.options.opacity) / 255.0;
        let mode = plan.options.blend_mode;
        let first_after = if mode == BlendMode::SourceOver {
            self.composite_source_over(
                cmd,
                parent,
                plan,
                cur,
                sets,
                parent_clip_depth,
                parent_first,
                opacity,
            )?
        } else {
            self.composite_blend(
                cmd,
                parent,
                plan,
                cur,
                parent_clip_depth,
                parent_first,
                opacity,
                mode,
            )?
        };
        self.stats.pixels_processed += (plan.width as u64) * (plan.height as u64);
        self.ts_end(cmd, query_pool);
        Ok(first_after)
    }

    #[allow(clippy::too_many_arguments)]
    fn composite_source_over(
        &mut self,
        cmd: VkCommandBuffer,
        parent: &RecordTarget,
        plan: &LayerPlan,
        cur_entry: usize,
        sets: &LayerSets,
        parent_clip_depth: u32,
        parent_first: bool,
        opacity: f32,
    ) -> GpuResult<bool> {
        // SAFETY: cmd recording; handles from this backend.
        unsafe {
            let (rp, fb) = if parent_first {
                (parent.rp_clear, parent.fb_clear)
            } else {
                (parent.rp_load, parent.fb_load)
            };
            let clear = if parent_first {
                Some(if parent.is_layer {
                    [0.0; 4]
                } else {
                    super::super::color_to_f32(self.background)
                })
            } else {
                None
            };
            self.begin_pass_raw(cmd, rp, fb, parent.width, parent.height, clear)?;
            let stencil = parent_clip_depth > 0;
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
                )?(cmd, VK_STENCIL_FACE_FRONT_AND_BACK_BIT, parent_clip_depth);
            }
            let set = if stencil {
                sets.set_cur_composite_stencil
            } else {
                sets.set_cur_composite
            };
            self.bind_set_only(cmd, pipe.layout, set)?;
            self.bind_effect_buffers(cmd)?;
            let scissor = self.effective_scissor();
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_set_scissor, "vkCmdSetScissor")?(
                cmd, 0, 1, &scissor
            );
            let ndc = Self::dev_rect_ndc(
                parent,
                plan.origin_x as f32,
                plan.origin_y as f32,
                plan.width as f32,
                plan.height as f32,
            );
            let entry_dims = {
                let e = self.target_pool.get(cur_entry);
                (e.width, e.height)
            };
            let first = self.append_effect_quad(
                ndc,
                Self::sub_uv(plan.width, plan.height, entry_dims.0, entry_dims.1),
                Self::ZERO_LOGICAL,
                [opacity, 0.0, 0.0, 0.0],
                [0.0; 4],
                [0.0; 4],
            );
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            self.stats.draw_calls += 1;
            self.stats.effect_passes += 1;
            Ok(false)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn composite_blend(
        &mut self,
        cmd: VkCommandBuffer,
        parent: &RecordTarget,
        plan: &LayerPlan,
        cur_entry: usize,
        parent_clip_depth: u32,
        parent_first: bool,
        opacity: f32,
        mode: BlendMode,
    ) -> GpuResult<bool> {
        // SAFETY: cmd recording; snapshot + subpass flow as
        // documented on snapshot_segment.
        unsafe {
            if parent_first {
                self.begin_pass_raw(
                    cmd,
                    parent.rp_clear,
                    parent.fb_clear,
                    parent.width,
                    parent.height,
                    Some(if parent.is_layer {
                        [0.0; 4]
                    } else {
                        super::super::color_to_f32(self.background)
                    }),
                )?;
                self.end_pass_raw(cmd)?;
            }
            let layout = self.scratch_layout_of(parent);
            let new_layout = self.snapshot_segment(
                cmd,
                parent.color_image,
                parent.final_layout,
                parent.scratch_image,
                layout,
                (parent.width, parent.height),
            )?;
            self.store_scratch_layout(parent, new_layout);
            self.begin_pass_raw(
                cmd,
                parent.rp_text,
                parent.fb_text,
                parent.width,
                parent.height,
                None,
            )?;
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_next_subpass, "vkCmdNextSubpass")?(
                cmd,
                VK_SUBPASS_CONTENTS_INLINE,
            );
            let stencil = parent_clip_depth > 0;
            let (pipe_h, pipe_layout) = if stencil {
                let pipe = self
                    .blend_stencil_pipeline
                    .as_ref()
                    .expect("created in new");
                (pipe.pipeline, pipe.layout)
            } else {
                let pipe = self.blend_pipeline.as_ref().expect("created in new");
                (pipe.pipeline, pipe.layout)
            };
            self.bind_pipeline_only(cmd, pipe_h)?;
            if stencil {
                self.ctx.lib.dev(
                    &self.ctx.lib.cmd_set_stencil_reference,
                    "vkCmdSetStencilReference",
                )?(cmd, VK_STENCIL_FACE_FRONT_AND_BACK_BIT, parent_clip_depth);
            }
            let cur_view = self.target_pool.get(cur_entry).color.view;
            let set = self.ensure_blend_set(parent.input_view, cur_view, stencil)?;
            self.bind_set_only(cmd, pipe_layout, set)?;
            self.bind_effect_buffers(cmd)?;
            let scissor = self.effective_scissor();
            self.ctx
                .lib
                .dev(&self.ctx.lib.cmd_set_scissor, "vkCmdSetScissor")?(
                cmd, 0, 1, &scissor
            );
            let ndc = Self::dev_rect_ndc(
                parent,
                plan.origin_x as f32,
                plan.origin_y as f32,
                plan.width as f32,
                plan.height as f32,
            );
            let bg = self.background;
            let entry_dims = {
                let e = self.target_pool.get(cur_entry);
                (e.width, e.height)
            };
            let first = self.append_effect_quad(
                ndc,
                Self::sub_uv(plan.width, plan.height, entry_dims.0, entry_dims.1),
                Self::ZERO_LOGICAL,
                [
                    opacity,
                    super::super::composition::blend::blend_mode_index(mode),
                    if parent.is_layer { 0.0 } else { 1.0 },
                    0.0,
                ],
                [0.0; 4],
                [
                    f32::from(bg.0) / 255.0,
                    f32::from(bg.1) / 255.0,
                    f32::from(bg.2) / 255.0,
                    0.0,
                ],
            );
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            self.stats.draw_calls += 1;
            self.stats.effect_passes += 1;
            Ok(false)
        }
    }
}
