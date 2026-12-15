//! Vulkan object factories and frame-slot ownership.
//!
//! Extracted from `mod.rs` in KPA-II.6 (mechanical move; no
//! behavior change): semaphore/sampler/descriptor/query-pool
//! creation, frame-slot construction and diagnostics naming.

use super::texture_cache::TextureKey;
use super::vulkan::commands::CommandResources;
use super::vulkan::ffi::*;
use super::vulkan::instance::VulkanContext;
use super::vulkan::loader::{GpuResult, check};

/// One frame-in-flight slot (native present mode): its own
/// command resources, acquire semaphore and timestamp pool.
pub(super) struct FrameSlot {
    pub(super) resources: CommandResources,
    pub(super) acquire_sem: VkSemaphore,
    pub(super) query_pool: VkQueryPool,
    /// Submission recorded into this slot (M09.3).
    pub(super) submission: u64,
    /// Whether this slot's query pool was reset+written
    /// by a recorded frame (reading unwritten queries is
    /// a validation error, VUID-09401).
    pub(super) queries_written: bool,
    pub(super) device: VkDevice,
    pub(super) destroy_semaphore: Option<super::vulkan::loader::PFN_vkDestroySemaphore>,
    pub(super) destroy_query_pool: Option<super::vulkan::loader::PFN_vkDestroyQueryPool>,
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

/// Human-readable VkFormat name for diagnostics.
pub(super) fn format_name(format: u32) -> String {
    match format {
        37 => "R8G8B8A8_UNORM".to_string(),
        44 => "B8G8R8A8_UNORM".to_string(),
        43 => "R8G8B8A8_SRGB".to_string(),
        50 => "B8G8R8A8_SRGB".to_string(),
        other => format!("VK_FORMAT_{other}"),
    }
}

/// Human-readable VkSurfaceTransformFlagBitsKHR name.
pub(super) fn transform_name(bits: u32) -> String {
    match bits {
        1 => "IDENTITY".to_string(),
        2 => "ROTATE_90".to_string(),
        4 => "ROTATE_180".to_string(),
        8 => "ROTATE_270".to_string(),
        16 => "HORIZONTAL_FLIP".to_string(),
        32 => "HORIZONTAL_MIRROR_ROTATE_90".to_string(),
        64 => "HORIZONTAL_MIRROR_ROTATE_270".to_string(),
        other => format!("TRANSFORM_{other}"),
    }
}

pub(super) fn create_semaphore(ctx: &VulkanContext) -> GpuResult<VkSemaphore> {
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

pub(super) fn texture_key(image: &crate::widgets::RgbImage) -> TextureKey {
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
pub(super) fn page_dim_for_device(max_image_dimension_2d: u32) -> u32 {
    let mut dim = 256;
    while dim < 1024 && dim * 2 <= max_image_dimension_2d {
        dim *= 2;
    }
    dim
}

pub(super) fn create_sampler(ctx: &VulkanContext) -> GpuResult<VkSampler> {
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

pub(super) fn create_descriptor_pool(ctx: &VulkanContext) -> GpuResult<VkDescriptorPool> {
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

pub(super) fn create_query_pool(ctx: &VulkanContext) -> GpuResult<VkQueryPool> {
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
            query_count: 64,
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

pub(super) fn make_frame_slot(ctx: &VulkanContext) -> GpuResult<FrameSlot> {
    let resources = CommandResources::create(ctx)?;
    let acquire_sem = create_semaphore(ctx)?;
    let query_pool = create_query_pool(ctx)?;
    Ok(FrameSlot {
        resources,
        acquire_sem,
        query_pool,
        queries_written: false,
        device: ctx.device,
        destroy_semaphore: ctx.lib.destroy_semaphore,
        destroy_query_pool: ctx.lib.destroy_query_pool,
        submission: 0,
    })
}

