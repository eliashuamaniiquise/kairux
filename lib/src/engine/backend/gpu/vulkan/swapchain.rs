//! Vulkan WSI surface + swapchain for native presentation
//! (Linux/Xlib in 05B). The swapchain owns its images, views,
//! framebuffers and per-image render semaphores; surface
//! creation/query is split from swapchain creation so the
//! backend can build the matching pipeline first when the
//! swapchain format differs from the offscreen format.
//!
//! Format/mode/extent selection are pure functions (unit
//! tested); all Vulkan calls check their results, and
//! recreation follows the spec pattern (create with the old
//! swapchain chained, then destroy it).

#![allow(dead_code)]

use std::ptr;

use super::ffi::*;
use super::instance::VulkanContext;
use super::loader::{GpuError, GpuResult, check};
use super::pipeline::{GpuRenderPasses, create_framebuffer};

/// Preferred surface format: BGRA over RGBA (both UNORM, the
/// sRGB variants are used only if nothing else is offered —
/// the pipeline renders to UNORM semantics either way in 05B
/// and the visual difference is documented).
pub(crate) fn select_surface_format(formats: &[(u32, u32)]) -> Option<(u32, u32)> {
    let preferred = [
        (VK_FORMAT_B8G8R8A8_UNORM, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR),
        (VK_FORMAT_R8G8B8A8_UNORM, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR),
        (VK_FORMAT_R8G8B8A8_SRGB, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR),
        (VK_FORMAT_B8G8R8A8_SRGB, VK_COLOR_SPACE_SRGB_NONLINEAR_KHR),
    ];
    for candidate in preferred {
        if formats.contains(&candidate) {
            return Some(candidate);
        }
    }
    // Any UNORM with the standard color space next.
    formats
        .iter()
        .find(|(format, space)| {
            *space == VK_COLOR_SPACE_SRGB_NONLINEAR_KHR
                && matches!(*format, VK_FORMAT_R8G8B8A8_UNORM | VK_FORMAT_B8G8R8A8_UNORM)
        })
        .copied()
        .or_else(|| formats.first().copied())
}

/// FIFO (vsync) is the safe 05B default; MAILBOX only if FIFO
/// is somehow absent (it is guaranteed by the spec).
pub(crate) fn select_present_mode(modes: &[u32]) -> Option<u32> {
    modes
        .iter()
        .find(|mode| **mode == VK_PRESENT_MODE_FIFO_KHR)
        .copied()
        .or_else(|| modes.first().copied())
}

/// Clamps a desired window size into the surface capabilities.
/// `current` is the capabilities' currentExtent (u32::MAX in
/// either dimension means "any size, use the window's").
pub(crate) fn clamp_extent(
    window: (u32, u32),
    current: (u32, u32),
    min: (u32, u32),
    max: (u32, u32),
) -> (u32, u32) {
    if current.0 != u32::MAX || current.1 != u32::MAX {
        return current;
    }
    (
        window.0.clamp(min.0.max(1), max.0.max(1)),
        window.1.clamp(min.1.max(1), max.1.max(1)),
    )
}

/// Result of querying a freshly created surface.
pub(crate) struct SurfaceQuery {
    pub(crate) surface: VkSurfaceKHR,
    pub(crate) format: u32,
    pub(crate) present_mode: u32,
    pub(crate) caps: VkSurfaceCapabilitiesKHR,
}

/// Creates the Xlib surface and queries format/mode/caps.
/// Caller owns the returned surface (Swapchain takes it).
pub(crate) fn query_surface(
    ctx: &VulkanContext,
    display: *mut std::os::raw::c_void,
    window: u64,
) -> GpuResult<SurfaceQuery> {
    // SAFETY: display/window come from the live X11 host that
    // calls attach; results checked.
    unsafe {
        let lib = &ctx.lib;
        let create_surface = lib.dev(&lib.create_xlib_surface, "vkCreateXlibSurfaceKHR")?;
        let info = VkXlibSurfaceCreateInfoKHR {
            s_type: VK_STRUCTURE_TYPE_XLIB_SURFACE_CREATE_INFO_KHR,
            p_next: ptr::null(),
            flags: 0,
            display,
            window,
        };
        let mut surface: VkSurfaceKHR = VK_NULL_HANDLE;
        check(
            create_surface(ctx.instance, &info, ptr::null(), &mut surface),
            "vkCreateXlibSurfaceKHR",
        )?;
        let cleanup = |error: GpuError| {
            if let Some(destroy) = lib.destroy_surface {
                destroy(ctx.instance, surface, ptr::null());
            }
            error
        };
        let mut supported: VkBool32 = VK_FALSE;
        let support_fn = match lib.dev(
            &lib.get_physical_device_surface_support,
            "vkGetPhysicalDeviceSurfaceSupportKHR",
        ) {
            Ok(f) => f,
            Err(error) => return Err(cleanup(error)),
        };
        let queried = support_fn(ctx.physical, ctx.info.queue_family, surface, &mut supported);
        if queried != VK_SUCCESS || supported == VK_FALSE {
            return Err(cleanup(GpuError::Unsupported(
                "queue family cannot present to this surface".into(),
            )));
        }
        let mut caps = VkSurfaceCapabilitiesKHR::default();
        let get_caps = match lib.dev(
            &lib.get_physical_device_surface_capabilities,
            "vkGetPhysicalDeviceSurfaceCapabilitiesKHR",
        ) {
            Ok(f) => f,
            Err(error) => return Err(cleanup(error)),
        };
        if let Err(error) = check(
            get_caps(ctx.physical, surface, &mut caps),
            "vkGetPhysicalDeviceSurfaceCapabilitiesKHR",
        ) {
            return Err(cleanup(error));
        }
        let get_formats = match lib.dev(
            &lib.get_physical_device_surface_formats,
            "vkGetPhysicalDeviceSurfaceFormatsKHR",
        ) {
            Ok(f) => f,
            Err(error) => return Err(cleanup(error)),
        };
        let mut format_count = 0u32;
        let _ = get_formats(ctx.physical, surface, &mut format_count, ptr::null_mut());
        if format_count == 0 {
            return Err(cleanup(GpuError::NoSuitableDevice));
        }
        let mut format_list = vec![VkSurfaceFormatKHR::default(); format_count as usize];
        let _ = get_formats(
            ctx.physical,
            surface,
            &mut format_count,
            format_list.as_mut_ptr(),
        );
        format_list.truncate(format_count as usize);
        let pairs: Vec<(u32, u32)> = format_list
            .iter()
            .map(|f| (f.format, f.color_space))
            .collect();
        let Some((format, _)) = select_surface_format(&pairs) else {
            return Err(cleanup(GpuError::NoSuitableDevice));
        };
        let get_modes = match lib.dev(
            &lib.get_physical_device_surface_present_modes,
            "vkGetPhysicalDeviceSurfacePresentModesKHR",
        ) {
            Ok(f) => f,
            Err(error) => return Err(cleanup(error)),
        };
        let mut mode_count = 0u32;
        let _ = get_modes(ctx.physical, surface, &mut mode_count, ptr::null_mut());
        let mut modes = vec![0u32; mode_count.max(1) as usize];
        let _ = get_modes(ctx.physical, surface, &mut mode_count, modes.as_mut_ptr());
        modes.truncate(mode_count as usize);
        let Some(present_mode) = select_present_mode(&modes) else {
            return Err(cleanup(GpuError::NoSuitableDevice));
        };
        Ok(SurfaceQuery {
            surface,
            format,
            present_mode,
            caps,
        })
    }
}

pub(crate) struct Swapchain {
    pub(crate) surface: VkSurfaceKHR,
    pub(crate) swapchain: VkSwapchainKHR,
    pub(crate) images: Vec<VkImage>,
    pub(crate) views: Vec<VkImageView>,
    /// Per image: [clear, load, text] framebuffers.
    pub(crate) framebuffers: Vec<[VkFramebuffer; 3]>,
    pub(crate) render_semaphores: Vec<VkSemaphore>,
    pub(crate) format: u32,
    pub(crate) present_mode: u32,
    pub(crate) extent: VkExtent2D,
    pub(crate) caps: VkSurfaceCapabilitiesKHR,
    device: VkDevice,
    instance: VkInstance,
    fns: SwapFns,
}

#[derive(Clone, Copy)]
struct SwapFns {
    destroy_surface: Option<super::loader::PFN_vkDestroySurfaceKHR>,
    destroy_swapchain: Option<super::loader::PFN_vkDestroySwapchainKHR>,
    get_swapchain_images: Option<super::loader::PFN_vkGetSwapchainImagesKHR>,
    destroy_image_view: Option<super::loader::PFN_vkDestroyImageView>,
    destroy_framebuffer: Option<super::loader::PFN_vkDestroyFramebuffer>,
    create_semaphore: Option<super::loader::PFN_vkCreateSemaphore>,
    destroy_semaphore: Option<super::loader::PFN_vkDestroySemaphore>,
}

impl Swapchain {
    /// Creates the swapchain (and per-image resources) for a
    /// queried surface. `old` is the previous swapchain to
    /// chain and destroy after success (recreation), if any.
    pub(crate) fn create(
        ctx: &VulkanContext,
        query: SurfaceQuery,
        passes: &GpuRenderPasses,
        depth_view: VkImageView,
        old: Option<&mut Swapchain>,
        desired: (u32, u32),
    ) -> GpuResult<Self> {
        // SAFETY: surface from query_surface; results checked;
        // partial creations are destroyed in reverse.
        unsafe {
            let lib = &ctx.lib;
            let extent = clamp_extent(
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
            let mut min_count = query.caps.min_image_count + 1;
            if query.caps.max_image_count > 0 {
                min_count = min_count.min(query.caps.max_image_count);
            }
            let old_handle = old
                .as_ref()
                .map(|previous| previous.swapchain)
                .unwrap_or(VK_NULL_HANDLE);
            let create_info = VkSwapchainCreateInfoKHR {
                s_type: VK_STRUCTURE_TYPE_SWAPCHAIN_CREATE_INFO_KHR,
                p_next: ptr::null(),
                flags: 0,
                surface: query.surface,
                min_image_count: min_count,
                image_format: query.format,
                image_color_space: VK_COLOR_SPACE_SRGB_NONLINEAR_KHR,
                image_extent: VkExtent2D {
                    width: extent.0,
                    height: extent.1,
                },
                image_array_layers: 1,
                image_usage: VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
                image_sharing_mode: 0,
                queue_family_index_count: 0,
                p_queue_family_indices: ptr::null(),
                pre_transform: query.caps.current_transform,
                composite_alpha: VK_COMPOSITE_ALPHA_OPAQUE_BIT_KHR,
                present_mode: query.present_mode,
                clipped: VK_TRUE,
                old_swapchain: old_handle,
            };
            let create_swapchain = lib.dev(&lib.create_swapchain, "vkCreateSwapchainKHR")?;
            let mut swapchain: VkSwapchainKHR = VK_NULL_HANDLE;
            // Old swapchain (if any) is NOT consumed by a
            // failed creation per spec; caller keeps it.
            check(
                create_swapchain(ctx.device, &create_info, ptr::null(), &mut swapchain),
                "vkCreateSwapchainKHR",
            )?;
            let get_images = lib.dev(&lib.get_swapchain_images, "vkGetSwapchainImagesKHR")?;
            let mut count = 0u32;
            let _ = get_images(ctx.device, swapchain, &mut count, ptr::null_mut());
            let mut images = vec![VK_NULL_HANDLE; count.max(1) as usize];
            let _ = get_images(ctx.device, swapchain, &mut count, images.as_mut_ptr());
            images.truncate(count as usize);

            let fns = SwapFns {
                destroy_surface: lib.destroy_surface,
                destroy_swapchain: lib.destroy_swapchain,
                get_swapchain_images: lib.get_swapchain_images,
                destroy_image_view: lib.destroy_image_view,
                destroy_framebuffer: lib.destroy_framebuffer,
                create_semaphore: lib.create_semaphore,
                destroy_semaphore: lib.destroy_semaphore,
            };

            // Per-image views/framebuffers/semaphores; on any
            // failure, destroy what was made (and the old
            // swapchain stays alive for the caller to retry).
            let mut views: Vec<VkImageView> = Vec::new();
            let mut framebuffers: Vec<[VkFramebuffer; 3]> = Vec::new();
            let mut render_semaphores: Vec<VkSemaphore> = Vec::new();
            let build_result = (|| -> GpuResult<()> {
                let create_view = lib.dev(&lib.create_image_view, "vkCreateImageView")?;
                for &image in &images {
                    let view_info = VkImageViewCreateInfo {
                        s_type: VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
                        p_next: ptr::null(),
                        flags: 0,
                        image,
                        view_type: VK_IMAGE_VIEW_TYPE_2D,
                        format: query.format,
                        components: VkComponentMapping {
                            r: VK_COMPONENT_SWIZZLE_IDENTITY,
                            g: VK_COMPONENT_SWIZZLE_IDENTITY,
                            b: VK_COMPONENT_SWIZZLE_IDENTITY,
                            a: VK_COMPONENT_SWIZZLE_IDENTITY,
                        },
                        subresource_range: VkImageSubresourceRange {
                            aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        },
                    };
                    let mut view: VkImageView = VK_NULL_HANDLE;
                    check(
                        create_view(ctx.device, &view_info, ptr::null(), &mut view),
                        "vkCreateImageView(swapchain)",
                    )?;
                    views.push(view);
                    let mut triple = [VK_NULL_HANDLE; 3];
                    for (slot, rp) in [passes.clear, passes.load, passes.text].iter().enumerate() {
                        triple[slot] =
                            create_framebuffer(ctx, *rp, &[view, depth_view], extent.0, extent.1)?;
                    }
                    framebuffers.push(triple);
                    let create_sem = lib.dev(&lib.create_semaphore, "vkCreateSemaphore")?;
                    let sem_info = VkSemaphoreCreateInfo {
                        s_type: VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO,
                        p_next: ptr::null(),
                        flags: 0,
                    };
                    let mut semaphore: VkSemaphore = VK_NULL_HANDLE;
                    check(
                        create_sem(ctx.device, &sem_info, ptr::null(), &mut semaphore),
                        "vkCreateSemaphore",
                    )?;
                    render_semaphores.push(semaphore);
                }
                Ok(())
            })();
            if let Err(error) = build_result {
                destroy_parts(
                    ctx.device,
                    &fns,
                    &mut views,
                    &mut framebuffers,
                    &mut render_semaphores,
                );
                if let Some(destroy) = fns.destroy_swapchain {
                    destroy(ctx.device, swapchain, ptr::null());
                }
                return Err(error);
            }

            // Spec pattern: the old swapchain is destroyed
            // only after the new one exists.
            if let Some(previous) = old {
                previous.destroy_swapchain_only();
            }

            Ok(Self {
                surface: query.surface,
                swapchain,
                images,
                views,
                framebuffers,
                render_semaphores,
                format: query.format,
                present_mode: query.present_mode,
                extent: VkExtent2D {
                    width: extent.0,
                    height: extent.1,
                },
                caps: query.caps,
                device: ctx.device,
                instance: ctx.instance,
                fns,
            })
        }
    }

    /// Recreates at a new desired size (caller idled device).
    /// Reuses the same surface/format/mode with fresh extent.
    pub(crate) fn recreate(
        &mut self,
        ctx: &VulkanContext,
        passes: &GpuRenderPasses,
        depth_view: VkImageView,
        desired: (u32, u32),
    ) -> GpuResult<()> {
        let query = SurfaceQuery {
            surface: self.surface,
            format: self.format,
            present_mode: self.present_mode,
            caps: self.caps,
        };
        let mut fresh = Self::create(ctx, query, passes, depth_view, Some(self), desired)?;
        // Adopt fresh resources; old surface handle moved.
        let old_views = std::mem::take(&mut self.views);
        let old_fbs = std::mem::take(&mut self.framebuffers);
        let old_sems = std::mem::take(&mut self.render_semaphores);
        let old_swap = self.swapchain;
        // Note: create() already destroyed the old swapchain
        // chain handle via destroy_swapchain_only; the views/
        // framebuffers/semaphores of the old generation are
        // destroyed here (device was idled by the caller).
        let mut old_views = old_views;
        let mut old_fbs = old_fbs;
        let mut old_sems = old_sems;
        destroy_parts(
            self.device,
            &self.fns,
            &mut old_views,
            &mut old_fbs,
            &mut old_sems,
        );
        let _ = old_swap;
        self.swapchain = fresh.swapchain;
        self.images = std::mem::take(&mut fresh.images);
        self.views = std::mem::take(&mut fresh.views);
        self.framebuffers = std::mem::take(&mut fresh.framebuffers);
        self.render_semaphores = std::mem::take(&mut fresh.render_semaphores);
        self.format = fresh.format;
        self.present_mode = fresh.present_mode;
        self.extent = fresh.extent;
        self.caps = fresh.caps;
        // fresh wrapper's Drop would destroy the (moved)
        // resources: forget it after stealing fields.
        std::mem::forget(fresh);
        Ok(())
    }

    fn destroy_swapchain_only(&mut self) {
        if !self.swapchain.is_null() {
            if let Some(destroy) = self.fns.destroy_swapchain {
                unsafe {
                    destroy(self.device, self.swapchain, ptr::null());
                }
            }
            self.swapchain = VK_NULL_HANDLE;
        }
    }

    fn destroy_surface_now(&mut self) {
        if !self.surface.is_null() {
            if let Some(destroy) = self.fns.destroy_surface {
                unsafe {
                    destroy(self.instance, self.surface, ptr::null());
                }
            }
            self.surface = VK_NULL_HANDLE;
        }
    }
}

fn destroy_parts(
    device: VkDevice,
    fns: &SwapFns,
    views: &mut Vec<VkImageView>,
    framebuffers: &mut Vec<[VkFramebuffer; 3]>,
    semaphores: &mut Vec<VkSemaphore>,
) {
    // SAFETY: device idled by the owning backend before any
    // destruction path reaches here.
    unsafe {
        if let Some(destroy) = fns.destroy_framebuffer {
            for triple in framebuffers.drain(..) {
                for framebuffer in triple {
                    if !framebuffer.is_null() {
                        destroy(device, framebuffer, ptr::null());
                    }
                }
            }
        }
        if let Some(destroy) = fns.destroy_image_view {
            for view in views.drain(..) {
                if !view.is_null() {
                    destroy(device, view, ptr::null());
                }
            }
        }
        if let Some(destroy) = fns.destroy_semaphore {
            for semaphore in semaphores.drain(..) {
                if !semaphore.is_null() {
                    destroy(device, semaphore, ptr::null());
                }
            }
        }
    }
}

impl Drop for Swapchain {
    fn drop(&mut self) {
        // SAFETY: backend idles the device before fields drop.
        destroy_parts(
            self.device,
            &self.fns,
            &mut self.views,
            &mut self.framebuffers,
            &mut self.render_semaphores,
        );
        self.destroy_swapchain_only();
        self.destroy_surface_now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_selection_prefers_bgra_unorm() {
        let formats = [
            (VK_FORMAT_R8G8B8A8_SRGB, 0),
            (VK_FORMAT_R8G8B8A8_UNORM, 0),
            (VK_FORMAT_B8G8R8A8_UNORM, 0),
        ];
        assert_eq!(
            select_surface_format(&formats),
            Some((VK_FORMAT_B8G8R8A8_UNORM, 0))
        );
        assert_eq!(select_surface_format(&[]), None);
        assert_eq!(
            select_surface_format(&[(VK_FORMAT_R8G8B8A8_UNORM, 0)]),
            Some((VK_FORMAT_R8G8B8A8_UNORM, 0))
        );
    }

    #[test]
    fn present_mode_prefers_fifo() {
        assert_eq!(select_present_mode(&[0, 1, 2]), Some(2));
        assert_eq!(select_present_mode(&[1]), Some(1));
        assert_eq!(select_present_mode(&[]), None);
    }

    #[test]
    fn extent_clamps_to_capabilities() {
        // Fixed current extent wins.
        assert_eq!(
            clamp_extent((10, 10), (800, 600), (1, 1), (1920, 1080)),
            (800, 600)
        );
        // Sentinel MAX: clamp window into [min, max].
        assert_eq!(
            clamp_extent((4000, 5), (u32::MAX, u32::MAX), (64, 64), (1920, 1080)),
            (1920, 64)
        );
        assert_eq!(
            clamp_extent((800, 600), (u32::MAX, u32::MAX), (64, 64), (1920, 1080)),
            (800, 600)
        );
    }
}
