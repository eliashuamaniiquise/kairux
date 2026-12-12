//! Hand-written Vulkan plumbing: dynamic loader, instance /
//! device selection, memory, pipeline and command resources.
//! No external Vulkan bindings — see `ffi.rs` for the exact
//! (small) ABI surface and why it stays small.

pub(crate) mod commands;
pub(crate) mod ffi;
pub(crate) mod instance;
pub(crate) mod loader;
pub(crate) mod memory;
pub(crate) mod pipeline;
pub(crate) mod swapchain;
pub(crate) mod wsi;
