//! Xlib surface creation (`VK_KHR_xlib_surface`).

use std::ptr;

use super::super::ffi::*;
use super::super::instance::VulkanContext;
use super::super::loader::{GpuResult, check};

/// Creates an Xlib surface. `display`/`window` come from
/// the live X11 host that calls attach.
pub(crate) fn create(
    ctx: &VulkanContext,
    display: *mut std::os::raw::c_void,
    window: u64,
) -> GpuResult<VkSurfaceKHR> {
    // SAFETY: display/window owned by the X11 host;
    // result checked before the handle is used.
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
        Ok(surface)
    }
}
