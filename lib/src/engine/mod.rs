//! Motor gráfico por software de Kairux.
//!
//! Pipeline por frame: `Layout` mide y dispone el árbol `View`;
//! el `Compositor` emite una `DisplayList` de `DrawCommand`
//! (independiente del backend); un `RenderBackend` la ejecuta
//! —hoy el CPU, que reutiliza `Painter` y `Surface` tal cual—.
//! `Frame` orquesta las tres fases, posee el backend, el
//! `FontManager` tipográfico persistente (su caché sobrevive
//! entre renders) y el estado de interacción/scroll, que sigue
//! registrándose durante la composición (no forma parte de la
//! lista de comandos).
//!
//! Dependencias: Engine consume Core (`View`, `Color`, geometría
//! de layout) y Typography (`FontManager`, gamma, layout de
//! texto). Core y Typography no dependen de Engine, y Engine no
//! depende de widgets concretos ni de las plataformas nativas.
//! Solo `Frame` y `FrameStats` son públicos; el resto de módulos
//! son internos.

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
mod raster;
mod surface;

pub use backend::{BackendPreference, NativeSurface, PresentMode, VectorRasterMode};
pub use frame::{Frame, FrameStats, GpuInfo};
pub(crate) use frame::ScrollArea;
pub use layout_debug::{LayoutDebugConfig, OverflowAxis, OverflowReport};
