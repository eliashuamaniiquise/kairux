//! Separable Gaussian blur passes (Phase 05D).
//!
//! Two fragment passes (horizontal then vertical) over
//! premultiplied channels with clamped-edge sampling —
//! the fragment strategy was chosen over compute/storage
//! images because it needs no optional device features
//! and matches the CPU kernel exactly (radius
//! `ceil(3σ)` capped at 192, σ clamped to 64 physical
//! pixels, normalized weights). No readback: ping-pong
//! between pooled targets inside the same submission.

use super::super::vulkan::ffi::*;
use super::super::vulkan::loader::GpuResult;
use super::GpuBackend;

/// CPU-identical sigma handling: physical pixels,
/// clamped to `0..=64`, non-finite becomes identity (0).
pub(crate) fn sigma_physical(sigma: f32, density: f32) -> f32 {
    let phys = sigma * density;
    if phys.is_finite() {
        phys.clamp(0.0, 64.0)
    } else {
        0.0
    }
}

fn blur_radius(sigma: f32) -> f32 {
    if sigma <= 0.0 {
        0.0
    } else {
        (sigma * 3.0).ceil().min(192.0)
    }
}

impl GpuBackend {
    /// Blurs `src_entry` in place using `dst_entry` as the
    /// horizontal-pass scratch: H (src→dst), then V
    /// (dst→src). `set_src`/`set_dst` are blur-layout
    /// descriptor sets bound to the entries' color views.
    pub(crate) fn blur_passes(
        &mut self,
        cmd: VkCommandBuffer,
        src_entry: usize,
        dst_entry: usize,
        set_src: VkDescriptorSet,
        set_dst: VkDescriptorSet,
        sigma_phys: f32,
    ) -> GpuResult<()> {
        let blur = self.blur_pipeline.as_ref().expect("created in new");
        let (pipeline, layout) = (blur.pipeline, blur.layout);
        let radius = blur_radius(sigma_phys);
        // Horizontal: src -> dst (dst cleared).
        self.ensure_entry_sampled(cmd, src_entry)?;
        {
            let (rp, fb, w, h) = {
                let e = self.target_pool.get(dst_entry);
                (e.rp_clear, e.fb_clear, e.width, e.height)
            };
            self.begin_pass_raw(cmd, rp, fb, w, h, Some([0.0; 4]))?;
            self.bind_pipeline_only(cmd, pipeline)?;
            self.bind_set_only(cmd, layout, set_src)?;
            self.bind_effect_buffers(cmd)?;
            let first = self.append_effect_quad(
                Self::FULL_NDC,
                Self::FULL_UV,
                Self::ZERO_LOGICAL,
                [1.0, 0.0, 1.0 / w as f32, 1.0 / h as f32],
                [sigma_phys, radius, 0.0, 0.0],
                [0.0; 4],
            );
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            self.track_entry_pass_end(dst_entry);
        }
        // Vertical: dst -> src (src cleared).
        self.ensure_entry_sampled(cmd, dst_entry)?;
        {
            let (rp, fb, w, h) = {
                let e = self.target_pool.get(src_entry);
                (e.rp_clear, e.fb_clear, e.width, e.height)
            };
            self.begin_pass_raw(cmd, rp, fb, w, h, Some([0.0; 4]))?;
            self.bind_pipeline_only(cmd, pipeline)?;
            self.bind_set_only(cmd, layout, set_dst)?;
            self.bind_effect_buffers(cmd)?;
            let first = self.append_effect_quad(
                Self::FULL_NDC,
                Self::FULL_UV,
                Self::ZERO_LOGICAL,
                [0.0, 1.0, 1.0 / w as f32, 1.0 / h as f32],
                [sigma_phys, radius, 0.0, 0.0],
                [0.0; 4],
            );
            self.draw_quad(cmd, first)?;
            self.end_pass_raw(cmd)?;
            self.track_entry_pass_end(src_entry);
        }
        self.stats.effect_passes += 2;
        self.stats.pixels_processed += (self.target_pool.get(src_entry).width as u64)
            * (self.target_pool.get(src_entry).height as u64)
            * 2;
        Ok(())
    }
}
