//! Stable component identity — compatibility shim.
//!
//! `WidgetKey` moved to `core::view` in Phase M01
//! (ARQ-03) so core no longer depends on widgets; this
//! module re-exports it at the historical path. See
//! `core::WidgetKey` for the identity contract.

pub use crate::core::WidgetKey;
