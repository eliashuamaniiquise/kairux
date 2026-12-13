//! Layout debug configuration and overflow reports
//! (Phase 07H.2).
//!
//! The configuration is a plain value owned by the
//! `Frame` (installed by the host/`Runtime`, or claimed
//! per build through `BuildContext::set_layout_debug_config`):
//! there is no global mutable state. Inspector drawing and
//! report collection only run in debug builds
//! (`cfg(debug_assertions)`); in release the config is
//! stored but never acted on, so it costs no drawing, no
//! collection and no allocation. Layout results themselves
//! are identical in both profiles.

/// Central switchboard for the layout debug inspector.
///
/// Each flag enables one overlay family in the compositor:
/// overflow hazard stripes plus structured reports,
/// widget bounds, padding edges, safe-area edges,
/// hit-test regions, measured-vs-allocated constraints,
/// typography baselines, and the frame's damage regions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutDebugConfig {
    /// Hazard stripes on overflowing edges plus
    /// `OverflowReport` collection (see `Frame::overflow_reports`).
    pub overflow: bool,
    /// Outline of every node's allocated rect.
    pub bounds: bool,
    /// Outline of every node's content rect (inside its
    /// padding and safe-area insets).
    pub padding: bool,
    /// Outline of the rect a `SafeArea` node protects
    /// (inside its uniform padding only), so the band the
    /// safe insets consumed is visible between the two.
    pub safe_area: bool,
    /// Outlines of the registered hit-test regions.
    pub hit_regions: bool,
    /// Outline of each node's measured size at its origin
    /// (red when it differs from the allocated rect).
    pub constraints: bool,
    /// Baseline line across text nodes.
    pub baselines: bool,
    /// Outlines of the current frame's damage regions.
    pub damage: bool,
}

impl LayoutDebugConfig {
    /// Everything off (the default): zero inspector work.
    pub const fn none() -> Self {
        Self {
            overflow: false,
            bounds: false,
            padding: false,
            safe_area: false,
            hit_regions: false,
            constraints: false,
            baselines: false,
            damage: false,
        }
    }

    /// Every overlay on.
    pub const fn full() -> Self {
        Self {
            overflow: true,
            bounds: true,
            padding: true,
            safe_area: true,
            hit_regions: true,
            constraints: true,
            baselines: true,
            damage: true,
        }
    }

    /// True when any overlay is enabled.
    pub const fn any(&self) -> bool {
        self.overflow
            || self.bounds
            || self.padding
            || self.safe_area
            || self.hit_regions
            || self.constraints
            || self.baselines
            || self.damage
    }

    /// Compact bit form (frame-plan cache keys, diagnostics).
    pub const fn bits(&self) -> u8 {
        (self.overflow as u8)
            | ((self.bounds as u8) << 1)
            | ((self.padding as u8) << 2)
            | ((self.safe_area as u8) << 3)
            | ((self.hit_regions as u8) << 4)
            | ((self.constraints as u8) << 5)
            | ((self.baselines as u8) << 6)
            | ((self.damage as u8) << 7)
    }
}

/// Edge of a node a measured overflow spills past.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OverflowAxis {
    Left,
    Top,
    Right,
    Bottom,
}

/// One spilling edge of one node (Phase 07H.2).
///
/// Collected by the compositor in debug builds when the
/// overflow inspector is on, deduplicated by the `Frame`
/// (logged once per distinct report, never per frame).
/// Bounds are logical pixels of the node's allocated rect;
/// `amount` is how far the measured content extends past
/// the allocated edge on `axis`, in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct OverflowReport {
    /// Responsible node's kind (`"Column"`, `"Text"`,
    /// `"SafeArea"`, ...), from its content/flow.
    pub kind: &'static str,
    /// Live-region name or semantics label, when the node
    /// has one.
    pub label: Option<String>,
    /// Child-index path from the root (deterministic for
    /// a given tree shape).
    pub path: Vec<usize>,
    /// Which edge spills.
    pub axis: OverflowAxis,
    /// Spill magnitude in logical pixels.
    pub amount: usize,
    /// Allocated `(width, height)` of the node.
    pub allocated: (usize, usize),
    /// Measured `(width, height)` of the node (its natural
    /// size before the parent's allocation).
    pub measured: (usize, usize),
    /// Allocated logical bounds `(x, y, width, height)`.
    pub bounds: (f32, f32, f32, f32),
}
