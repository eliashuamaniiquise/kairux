//! Responsive and adaptive layout primitives (Phase 07C).
//!
//! A [`ViewportInfo`] snapshot describes the space a build
//! is composing for: window logical size, density,
//! system-bar insets, orientation and virtual-keyboard
//! occlusion. [`Breakpoints`] map an available width to a
//! [`SizeClass`] (compact/medium/expanded, Material-3 style
//! window size classes by default). Applications branch on
//! the size class — typically through [`pick`] or directly
//! on `ctx.viewport()` inside `build_with_context` — while
//! keeping the same widget keys, scroll ids and state, so
//! distribution changes preserve application state.
//!
//! Semantics of the metrics (hosts differ, so be precise):
//!
//! - `logical_width/height` are the *window* logical size.
//!   They are derived from the frame size plus insets
//!   (`ViewportInfo::from_frame`), because hosts like
//!   Android already lay the frame out inside the content
//!   rect (below the status bar).
//! - `insets` are the system-bar areas of the window
//!   outside the frame's drawable area.
//! - `available_width/height` subtract the insets: the
//!   drawable area the frame was given. On an
//!   `adjustResize` host this already shrinks when the
//!   virtual keyboard opens.
//! - `keyboard_height` is height occluded *inside* the
//!   available area (overlay keyboards); it is `0` on
//!   resized hosts, where `keyboard_visible` still signals
//!   that the keyboard is open. `visible_height` subtracts
//!   it from the available height.
//!
//! There is no global viewport state: the Runtime installs
//! insets/keyboard metrics into each build's diagnostics
//! snapshot, and `BuildContext::viewport()` reads them.

/// Orientation of the window viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
}

/// Window size class by available width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SizeClass {
    /// Phones in portrait (default: < 600 logical px).
    Compact,
    /// Large phones / tablets in portrait (600..840).
    Medium,
    /// Tablets landscape / desktops (>= 840).
    Expanded,
}

/// System-bar insets of the window, in logical pixels:
/// areas of the window outside the frame's drawable area
/// (status bar, navigation bar, ...).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowInsets {
    pub top: f32,
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
}

impl WindowInsets {
    pub const ZERO: Self = Self {
        top: 0.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    };

    pub fn horizontal(&self) -> f32 {
        (clean(self.left) + clean(self.right)).max(0.0)
    }

    pub fn vertical(&self) -> f32 {
        (clean(self.top) + clean(self.bottom)).max(0.0)
    }

    pub fn is_empty(&self) -> bool {
        self.horizontal() == 0.0 && self.vertical() == 0.0
    }

    /// Per-side saturating subtraction (Phase 07H.2):
    /// the part of these insets *not* already consumed by
    /// a host frame rect or an ancestor `SafeArea`, so
    /// nested safe areas never pad twice for the same
    /// system-bar area.
    pub fn saturating_sub(&self, consumed: WindowInsets) -> Self {
        Self {
            top: (clean(self.top) - clean(consumed.top)).max(0.0),
            left: (clean(self.left) - clean(consumed.left)).max(0.0),
            bottom: (clean(self.bottom) - clean(consumed.bottom)).max(0.0),
            right: (clean(self.right) - clean(consumed.right)).max(0.0),
        }
    }
}

/// Configurable width breakpoints for [`SizeClass`].
///
/// Defaults follow Material 3 window size classes
/// (compact < 600, medium < 840, expanded otherwise).
/// `new` sanitizes invalid bounds (non-finite, non-positive
/// or unordered) back to the defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Breakpoints {
    /// Widths below this are compact.
    pub compact_max_width: f32,
    /// Widths below this (and at/above the compact bound)
    /// are medium; widths at/above it are expanded.
    pub medium_max_width: f32,
}

impl Default for Breakpoints {
    fn default() -> Self {
        Self {
            compact_max_width: 600.0,
            medium_max_width: 840.0,
        }
    }
}

impl Breakpoints {
    pub const fn material3() -> Self {
        Self {
            compact_max_width: 600.0,
            medium_max_width: 840.0,
        }
    }

    pub fn new(compact_max_width: f32, medium_max_width: f32) -> Self {
        let defaults = Self::default();
        let compact = valid_bound(compact_max_width, defaults.compact_max_width);
        let medium = valid_bound(medium_max_width, defaults.medium_max_width);
        if medium <= compact {
            defaults
        } else {
            Self {
                compact_max_width: compact,
                medium_max_width: medium,
            }
        }
    }

    pub fn size_class(&self, width: f32) -> SizeClass {
        let width = clean(width);
        if width < self.compact_max_width {
            SizeClass::Compact
        } else if width < self.medium_max_width {
            SizeClass::Medium
        } else {
            SizeClass::Expanded
        }
    }

    /// True when `width` resolves to at least `class`.
    pub fn at_least(&self, width: f32, class: SizeClass) -> bool {
        self.size_class(width) >= class
    }
}

fn valid_bound(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        fallback
    }
}

fn clean(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Snapshot of the viewport a build composes for.
///
/// Prefer constructing it through `BuildContext::viewport()`
/// (Runtime-filled) or `ViewportInfo::from_frame`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportInfo {
    /// Window logical width (frame width + horizontal insets).
    pub logical_width: f32,
    /// Window logical height (frame height + vertical insets).
    pub logical_height: f32,
    /// Effective frame density (1.0 when unknown).
    pub density: f32,
    /// System-bar insets outside the drawable area.
    pub insets: WindowInsets,
    /// A virtual keyboard is currently open (or covering
    /// the window on overlay hosts).
    pub keyboard_visible: bool,
    /// Logical height occluded by the keyboard *inside* the
    /// available area. Zero on hosts that resize the window
    /// for the keyboard (`adjustResize`): there the
    /// available size already shrank and `keyboard_visible`
    /// is the adaptation signal.
    pub keyboard_height: f32,
    /// Reduced motion preference in effect (Phase 07G):
    /// filled by the Runtime/BuildContext from diagnostics;
    /// plain `from_frame` constructions report `false`.
    pub reduced_motion: bool,
}

impl ViewportInfo {
    /// Builds a viewport from a frame size (the drawable
    /// area) plus host-reported insets/keyboard metrics.
    pub fn from_frame(
        frame_width: f32,
        frame_height: f32,
        density: f32,
        insets: WindowInsets,
        keyboard_visible: bool,
        keyboard_height: f32,
    ) -> Self {
        let insets = WindowInsets {
            top: clean(insets.top),
            left: clean(insets.left),
            bottom: clean(insets.bottom),
            right: clean(insets.right),
        };
        Self {
            logical_width: clean(frame_width) + insets.horizontal(),
            logical_height: clean(frame_height) + insets.vertical(),
            density: if density.is_finite() && density > 0.0 {
                density
            } else {
                1.0
            },
            insets,
            keyboard_visible,
            keyboard_height: clean(keyboard_height),
            reduced_motion: false,
        }
    }

    /// A plain window size with no insets or keyboard.
    pub fn new(logical_width: f32, logical_height: f32, density: f32) -> Self {
        Self::from_frame(
            logical_width,
            logical_height,
            density,
            WindowInsets::ZERO,
            false,
            0.0,
        )
    }

    pub fn orientation(&self) -> Orientation {
        if self.logical_width > self.logical_height {
            Orientation::Landscape
        } else {
            Orientation::Portrait
        }
    }

    pub fn is_portrait(&self) -> bool {
        self.orientation() == Orientation::Portrait
    }

    pub fn is_landscape(&self) -> bool {
        self.orientation() == Orientation::Landscape
    }

    /// Width/height ratio (0 when height is unknown).
    pub fn aspect_ratio(&self) -> f32 {
        if self.logical_height > 0.0 {
            self.logical_width / self.logical_height
        } else {
            0.0
        }
    }

    /// Size class of the *available* width under `breakpoints`.
    pub fn size_class(&self, breakpoints: &Breakpoints) -> SizeClass {
        breakpoints.size_class(self.available_width())
    }

    /// Drawable width after horizontal insets.
    pub fn available_width(&self) -> f32 {
        (self.logical_width - self.insets.horizontal()).max(0.0)
    }

    /// Drawable height after vertical insets. On resized
    /// (keyboard) hosts this already excludes the keyboard.
    pub fn available_height(&self) -> f32 {
        (self.logical_height - self.insets.vertical()).max(0.0)
    }

    /// Height actually visible above an overlay keyboard.
    pub fn visible_height(&self) -> f32 {
        (self.available_height() - self.keyboard_height).max(0.0)
    }
}

impl Default for ViewportInfo {
    fn default() -> Self {
        Self::new(0.0, 0.0, 1.0)
    }
}

/// Picks one of three values by the viewport's size class.
/// All three are built by the caller (eager values, e.g.
/// views), so prefer it for small switches; for large
/// subtrees branch on `size_class` directly to avoid
/// building discarded layouts.
pub fn pick<T>(
    viewport: &ViewportInfo,
    breakpoints: &Breakpoints,
    compact: T,
    medium: T,
    expanded: T,
) -> T {
    match viewport.size_class(breakpoints) {
        SizeClass::Compact => compact,
        SizeClass::Medium => medium,
        SizeClass::Expanded => expanded,
    }
}
