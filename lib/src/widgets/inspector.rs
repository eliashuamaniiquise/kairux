//! Read-only widget/layout inspector snapshot (M09.2).
//!
//! The snapshot is captured during composition from the
//! applied view tree and its layout records — never a
//! second visual tree — and converted at the Runtime
//! boundary: raw widget keys stay crate-internal, text
//! payloads are never retained (lengths only), and the
//! public snapshot carries snapshot-local identities.

use std::collections::HashMap;

use crate::core::{BoxConstraints, Point, Transform2D};
use crate::widgets::{AccessibilityRole, WidgetKey};
use crate::{ButtonId, ScrollId};

/// Constraints a node was actually measured with
/// (LayoutBuilder nodes only; `None` elsewhere).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InspectorConstraints {
    pub min_width: usize,
    pub max_width: Option<usize>,
    pub min_height: usize,
    pub max_height: Option<usize>,
}

impl From<BoxConstraints> for InspectorConstraints {
    fn from(c: BoxConstraints) -> Self {
        Self {
            min_width: c.min_width,
            max_width: c.max_width,
            min_height: c.min_height,
            max_height: c.max_height,
        }
    }
}

/// A node's own render transform (M06.2), when its
/// content is a `Transform` subtree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InspectorTransform {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
    /// Origin kind tag: 0 top-left, 1 center, 2 bottom-right,
    /// 3 fractional (raw bits in `origin_xy`), 4 point.
    pub origin_kind: u8,
    pub origin_xy: (f32, f32),
}

/// One inspected node. All payloads are derived or
/// measured values; no text content is ever present.
#[derive(Debug, Clone, PartialEq)]
pub struct InspectorNode {
    /// Snapshot-local ordinal id (pre-order by path).
    pub id: u64,
    /// Parent ordinal id (`None` for the root).
    pub parent: Option<u64>,
    /// Child-index path from the root.
    pub path: Vec<usize>,
    /// Content kind name from the applied tree.
    pub kind: &'static str,
    /// Interaction identity when the node is a button.
    pub button_id: Option<ButtonId>,
    /// Scroll identity when the content is a `Scroll`.
    pub scroll_id: Option<ScrollId>,
    /// Allocated rect in logical px (x, y, w, h).
    pub logical_bounds: (f32, f32, f32, f32),
    /// Presented bounds in logical px: allocated rect
    /// mapped through the accumulated transform (AABB).
    pub presented_bounds: (f32, f32, f32, f32),
    /// Presented bounds in physical px (× density).
    pub physical_bounds: (f32, f32, f32, f32),
    /// Size the node measured at (before allocation).
    pub measured: (usize, usize),
    /// Constraints actually recorded for this node
    /// (LayoutBuilder nodes only).
    pub constraints: Option<InspectorConstraints>,
    /// Own transform, when the content is a transform.
    pub transform: Option<InspectorTransform>,
    /// Effective clip (left, top, right, bottom) at the
    /// node when captured.
    pub clip: (f32, f32, f32, f32),
    /// Overflow amounts (left, top, right, bottom) in
    /// logical px beyond the allocated rect.
    pub overflow: [usize; 4],
    /// Layout-space hit-test rect as registered this
    /// frame (pre-transform clip; pointer queries apply
    /// the inverse transform). `presented_bounds`
    /// carries the transformed visual rect.
    pub hit_bounds: Option<(f32, f32, f32, f32)>,
    /// Semantics role when exposed; payloads redacted.
    pub semantics_role: Option<AccessibilityRole>,
    /// Semantics label length in chars (never the text).
    pub label_len: Option<usize>,
    /// Semantics text value length in chars, when the
    /// value is textual (never the text itself).
    pub value_len: Option<usize>,
    /// Text content length for text-bearing content
    /// (never the text itself).
    pub text_len: Option<usize>,
    /// This node held logical focus at capture.
    pub focused: bool,
    /// Focus-trap depth from the destination registry
    /// (`None` when the node is not a focus destination).
    pub overlay_depth: Option<usize>,
    /// Index into the snapshot's retained-boundary list
    /// (boundary keys themselves are never exposed).
    pub retained_boundary: Option<u32>,
    /// The node roots gesture detector(s).
    pub has_gesture_detector: bool,
    /// The node was measured through a `LayoutBuilder`.
    pub has_layout_builder: bool,
}

/// One applied frame's inspection snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct InspectorSnapshot {
    /// Frame generation the snapshot was captured from.
    pub frame_id: u64,
    /// Configured node limit for this capture.
    pub node_limit: usize,
    /// True when the node limit truncated the capture.
    pub truncated: bool,
    /// Density applied to physical bounds.
    pub density: f32,
    /// Nodes in pre-order (parents before children).
    pub nodes: Vec<InspectorNode>,
    /// Ordinal of the focused node, if any.
    pub focused_node: Option<u64>,
    /// Number of retained boundaries referenced.
    pub retained_boundary_count: u32,
}

/// Crate-internal capture record: may carry widget keys
/// used for joining at the Runtime boundary; never
/// leaves the crate and never stores text payloads.
#[derive(Debug, Clone)]
pub(crate) struct RawInspectorNode {
    pub path: Vec<usize>,
    pub kind: &'static str,
    pub button_id: Option<ButtonId>,
    pub scroll_id: Option<ScrollId>,
    pub widget_key: Option<WidgetKey>,
    pub logical: (f32, f32, f32, f32),
    pub presented: (f32, f32, f32, f32),
    pub measured: (usize, usize),
    pub constraints: Option<InspectorConstraints>,
    pub transform: Option<InspectorTransform>,
    pub clip: (f32, f32, f32, f32),
    pub overflow: [usize; 4],
    pub semantics_role: Option<AccessibilityRole>,
    pub label_len: Option<usize>,
    pub value_len: Option<usize>,
    pub text_len: Option<usize>,
    pub retained_keys: Vec<WidgetKey>,
    pub has_gesture_detector: bool,
    pub has_layout_builder: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct RawInspectorSnapshot {
    pub frame_id: u64,
    pub node_limit: usize,
    pub truncated: bool,
    pub nodes: Vec<RawInspectorNode>,
}

/// Accumulator used during the composition walk.
#[derive(Debug)]
pub(crate) struct RawCapture {
    limit: usize,
    truncated: bool,
    nodes: Vec<RawInspectorNode>,
}

// Capture accumulates only under `debug_assertions`
// (see the frame composition walk); in release builds
// the type stays for the empty-capture plumbing.
#[cfg_attr(not(debug_assertions), allow(dead_code))]
impl RawCapture {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit: limit.max(1),
            truncated: false,
            nodes: Vec::new(),
        }
    }

    pub(crate) fn push(&mut self, node: RawInspectorNode) {
        if self.nodes.len() >= self.limit {
            self.truncated = true;
            return;
        }
        self.nodes.push(node);
    }

    pub(crate) fn is_full(&self) -> bool {
        self.nodes.len() >= self.limit
    }

    pub(crate) fn mark_truncated(&mut self) {
        self.truncated = true;
    }

    pub(crate) fn finish(self, frame_id: u64) -> RawInspectorSnapshot {
        RawInspectorSnapshot {
            frame_id,
            node_limit: self.limit,
            truncated: self.truncated,
            nodes: self.nodes,
        }
    }
}

/// One focus destination as the conversion needs it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct InspectorFocusInfo<'a> {
    pub key: &'a WidgetKey,
    pub button_id: Option<ButtonId>,
    pub overlay_depth: usize,
}

/// Converts a raw capture into the public snapshot:
/// assigns pre-order local ids, resolves parents by
/// path, joins hit rects by button id, focus by widget
/// key, and retained boundaries by local index — raw
/// keys never appear in the output.
pub(crate) fn convert_inspector_snapshot(
    raw: RawInspectorSnapshot,
    density: f32,
    focus_destinations: &[InspectorFocusInfo<'_>],
    focused_key: Option<&WidgetKey>,
    hit_rects: &HashMap<ButtonId, (f32, f32, f32, f32)>,
    retained_keys_sorted: &[WidgetKey],
) -> InspectorSnapshot {
    let mut nodes = raw.nodes;
    nodes.sort_by(|a, b| a.path.cmp(&b.path));
    let mut id_by_path: HashMap<Vec<usize>, u64> = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        id_by_path.insert(node.path.clone(), index as u64);
    }
    let depth_by_key: HashMap<&WidgetKey, usize> = focus_destinations
        .iter()
        .map(|d| (d.key, d.overlay_depth))
        .collect();
    let retained_index: HashMap<&WidgetKey, u32> = retained_keys_sorted
        .iter()
        .enumerate()
        .map(|(index, key)| (key, index as u32))
        .collect();
    let mut focused_node = None;
    let mut out = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.into_iter().enumerate() {
        let id = index as u64;
        let parent = if node.path.is_empty() {
            None
        } else {
            id_by_path.get(&node.path[..node.path.len() - 1]).copied()
        };
        let focused = node
            .widget_key
            .as_ref()
            .is_some_and(|key| focused_key == Some(key));
        if focused {
            focused_node = Some(id);
        }
        let overlay_depth = node
            .widget_key
            .as_ref()
            .and_then(|key| depth_by_key.get(key).copied())
            .or_else(|| {
                node.button_id.and_then(|button_id| {
                    focus_destinations
                        .iter()
                        .find(|d| d.button_id == Some(button_id))
                        .map(|d| d.overlay_depth)
                })
            });
        let retained_boundary = node
            .retained_keys
            .first()
            .and_then(|key| retained_index.get(key).copied());
        let hit_bounds = node.button_id.and_then(|id| hit_rects.get(&id).copied());
        out.push(InspectorNode {
            id,
            parent,
            path: node.path,
            kind: node.kind,
            button_id: node.button_id,
            scroll_id: node.scroll_id,
            logical_bounds: node.logical,
            presented_bounds: node.presented,
            physical_bounds: (
                node.presented.0 * density,
                node.presented.1 * density,
                node.presented.2 * density,
                node.presented.3 * density,
            ),
            measured: node.measured,
            constraints: node.constraints,
            transform: node.transform,
            clip: node.clip,
            overflow: node.overflow,
            hit_bounds,
            semantics_role: node.semantics_role,
            label_len: node.label_len,
            value_len: node.value_len,
            text_len: node.text_len,
            focused,
            overlay_depth,
            retained_boundary,
            has_gesture_detector: node.has_gesture_detector,
            has_layout_builder: node.has_layout_builder,
        });
    }
    InspectorSnapshot {
        frame_id: raw.frame_id,
        node_limit: raw.node_limit,
        truncated: raw.truncated,
        density,
        nodes: out,
        focused_node,
        retained_boundary_count: retained_keys_sorted.len() as u32,
    }
}

/// Presented AABB of a logical rect under `transform`.
// Only called by the debug-only inspector walk.
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub(crate) fn presented_aabb(
    transform: Transform2D,
    logical: (f32, f32, f32, f32),
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = logical;
    let corners = [
        transform.map_point(Point::new(x, y)),
        transform.map_point(Point::new(x + w, y)),
        transform.map_point(Point::new(x, y + h)),
        transform.map_point(Point::new(x + w, y + h)),
    ];
    let min_x = corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let min_y = corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let max_x = corners
        .iter()
        .map(|p| p.x)
        .fold(f32::NEG_INFINITY, f32::max);
    let max_y = corners
        .iter()
        .map(|p| p.y)
        .fold(f32::NEG_INFINITY, f32::max);
    (min_x, min_y, max_x - min_x, max_y - min_y)
}

/// Entries grouped by widget scope, identified by a
/// snapshot-local ordinal (scope strings themselves are
/// never exposed: they can carry application data).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopeCount {
    pub scope_id: u32,
    pub entries: usize,
}

/// One retained region's claim accounting, by local id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionCount {
    pub region_id: u32,
    pub claimed: usize,
    pub callbacks: usize,
    pub animations: usize,
}

/// Read-only runtime/memory accounting snapshot
/// (M09.4). Counts are exact where the Runtime owns the
/// ledger; byte fields are classified per-field in the
/// docs — estimates are never presented as exact
/// allocations, and no total is computed across
/// overlapping categories. Application-owned data
/// (Navigator entries, signal values, task payloads,
/// widget keys) is never included.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeSnapshot {
    /// StateStore entries currently retained.
    pub state_entries: usize,
    /// Entries per scope (local ids, sorted by scope).
    pub scopes: Vec<ScopeCount>,
    /// True when the scope list hit its cap.
    pub scopes_truncated: bool,
    /// Entries claimed outside any retained region.
    pub root_claimed_entries: usize,
    /// Retained regions with their claim accounting.
    pub retained_regions: Vec<RegionCount>,
    /// Signal subscriptions (total / region-owned).
    pub subscriptions_total: usize,
    pub subscriptions_regional: usize,
    /// Animation registry (total / active).
    pub animations_total: usize,
    pub animations_active: usize,
    /// Scheduler reports an animation deadline pending.
    pub scheduler_animation_active: bool,
    /// Registered scroll controllers / active activities.
    pub scroll_controllers: usize,
    pub scroll_activities_active: usize,
    /// Gesture detectors / bindings / live contacts.
    pub gesture_detectors: usize,
    pub gesture_bindings: usize,
    pub pointer_contacts: usize,
    /// Focus destinations / any focus held.
    pub focus_destinations: usize,
    pub focused_present: bool,
    /// Task hub (exact counters and queue depths).
    pub tasks_submitted: u64,
    pub tasks_delivered: u64,
    pub tasks_running: usize,
    pub tasks_queued: usize,
    pub tasks_pending_delivery: usize,
    /// Distinct preserved route entries currently
    /// retaining scoped state (M08.5 suffix registry).
    pub preserved_route_entries: usize,
    /// StateStore entries dropped by GC retention (lifetime).
    pub gc_reclaimed_total: u64,
    /// Glyph cache bytes (exact recorded allocation size).
    pub glyph_cache_bytes: usize,
    /// Framebuffer bytes estimate (w*h*3, not an allocation).
    pub framebuffer_bytes_estimate: usize,
    /// Retained draw-command bytes (approximate retained size).
    pub retained_commands_bytes_estimate: usize,
    /// DisplayList capacity bytes (vec capacity × element size).
    pub display_list_capacity_bytes: usize,
    /// Current intermediate surface bytes (recorded gauge).
    pub intermediate_bytes: usize,
    /// GPU memory held (backend logical accounting).
    pub gpu_memory_bytes: usize,
    /// GPU memory peak (backend logical accounting).
    pub gpu_memory_peak_bytes: usize,
}

/// Cap for the scope list in a runtime snapshot.
pub(crate) const RUNTIME_SNAPSHOT_SCOPE_CAP: usize = 128;
