//! Kairux software graphics engine.
//!
//! Per-frame pipeline: `Layout` measures and arranges the `View` tree;
//! the `Compositor` emits a `DisplayList` of `DrawCommand`s
//! (independent of the backend); a `RenderBackend` executes it
//! — today the CPU backend, which reuses `Painter` and `Surface` as-is —.
//! `Frame` orchestrates the three phases, owns the backend, the
//! persistent typographic `FontManager` (its cache survives
//! between renders) and the interaction/scroll state, which continues
//! to be recorded during composition (it is not part of the
//! command list).
//!
//! Dependencies: Engine consumes Core (`View`, `Color`, layout
//! geometry) and Typography (`FontManager`, gamma, text
//! layout). Core and Typography do not depend on Engine, and Engine does not
//! depend on concrete widgets or native platforms.
//! Only `Frame` and `FrameStats` are public; the remaining modules
//! are internal.

mod backend;
pub(super) mod canvas;
mod commands;
mod composition;
mod compositor;
mod display_list;
mod effects;
mod frame;
mod layout;
mod layout_cache;
mod layout_debug;
mod painter;
pub(crate) mod raster;
mod surface;

pub use backend::{BackendPreference, NativeSurface, PresentMode, VectorRasterMode};
pub(crate) use frame::ScrollArea;
pub use frame::{Frame, FrameStats, GpuInfo};
pub use layout_debug::{LayoutDebugConfig, OverflowAxis, OverflowReport};
