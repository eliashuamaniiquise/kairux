#![allow(dead_code, unused_imports)] // wired into recording incrementally

//! GPU composition (Phase 05D): pooled render targets,
//! the linear layer planner, and blend-mode numbering.
//! Layer/effect recording lives in `super::effects` and
//! the backend's `record_into` orchestration.

pub(super) mod blend;
pub(super) mod planner;
pub(super) mod render_target;

pub(super) use planner::{
    BackdropPlan, LayerPlan, MAX_LAYER_DEPTH, MAX_LAYER_PIXELS, NO_ENTRY, PlanOutput, RetainedLayers,
    ShadowPlan, layer_bounds, layer_compat_error, plan_layers,
};
pub(super) use render_target::{
    MAX_POOL_BYTES, MAX_POOL_ENTRIES, RecordTarget, ScratchOwner, TargetCreateParams, TargetPool,
};
