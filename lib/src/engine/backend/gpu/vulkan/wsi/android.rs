//! Android surface creation (`VK_KHR_android_surface`).
//!
//! `window` is an `ANativeWindow*` owned by the Android
//! host (acquired in `onNativeWindowCreated`, released
//! only after the backend detached). This module never
//! acquires/releases the window itself.

use std::ptr;

use super::super::ffi::*;
use super::super::instance::VulkanContext;
use super::super::loader::{GpuResult, check};

/// Creates an Android surface from an `ANativeWindow`.
pub(crate) fn create(
    ctx: &VulkanContext,
    window: *mut std::os::raw::c_void,
) -> GpuResult<VkSurfaceKHR> {
    // SAFETY: window is a live ANativeWindow reference
    // owned by the host for the attach duration; the
    // result is checked before the handle is used.
    unsafe {
        let lib = &ctx.lib;
        let create_surface = lib.dev(&lib.create_android_surface, "vkCreateAndroidSurfaceKHR")?;
        let info = VkAndroidSurfaceCreateInfoKHR {
            s_type: VK_STRUCTURE_TYPE_ANDROID_SURFACE_CREATE_INFO_KHR,
            p_next: ptr::null(),
            flags: 0,
            window,
        };
        let mut surface: VkSurfaceKHR = VK_NULL_HANDLE;
        check(
            create_surface(ctx.instance, &info, ptr::null(), &mut surface),
            "vkCreateAndroidSurfaceKHR",
        )?;
        Ok(surface)
    }
}
