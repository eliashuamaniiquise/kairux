//! Motor gráfico por software de Kairux.
//!
//! `Frame` orquesta el contexto gráfico y es propietario de la
//! `Surface`, del `FontManager` tipográfico persistente y del
//! estado de interacción/scroll. La implementación se reparte
//! en módulos internos: `surface` (framebuffer), `layout`
//! (medición y disposición), `painter` (primitivas y texto) y
//! `compositor` (recorrido de pintado).
//!
//! Dependencias: Engine consume Core (`View`, `Color`, geometría
//! de layout) y Typography (`FontManager`, gamma, layout de
//! texto). Core y Typography no dependen de Engine, y Engine no
//! depende de widgets concretos ni de las plataformas nativas.
//! Solo `Frame` es público; el resto de módulos son privados.

mod compositor;
mod frame;
mod layout;
mod painter;
mod surface;

pub use frame::Frame;
