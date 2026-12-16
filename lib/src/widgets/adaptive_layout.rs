//! KDX-R0.3 minimal adaptive layout primitives over the
//! existing authorities (`LayoutBuilder` constraints, `Row`/
//! `Column` flex distribution, `Container` sizing).
//!
//! These widgets deliberately reuse the LayoutBuilder
//! two-pass mechanism instead of adding a grid/aspect engine
//! to KLE: the Runtime measures the subtree, records the
//! exact allotment for the widget's key, and rebuilds once
//! with the corrected layout. Classification is therefore
//! container-relative by construction — a grid inside a
//! narrow sidebar computes columns from the sidebar width,
//! not from the whole window (KDX-R0 §11).
//!
//! Declarative `ui!` forms (`Grid { columns: Auto, .. }`,
//! `Responsive { compact { .. } }`) remain research targets
//! for KDX.6/KDX.7; these builder widgets are the runtime
//! primitives such syntax would expand onto.

use super::responsive::{
    Breakpoints, HeightBreakpoints, SizeClass, SizeClasses, classify_container,
};
use super::{BuildContext, Column, Container, CtxWidget, Expanded, Row, Widget, WidgetKey};
use crate::{BoxConstraints, View};

/// Column count for an adaptive grid:
/// `max(1, floor((available + gap) / (min_item + gap)))`,
/// capped by `max_columns` when given.
///
/// `available` is the container's maximum width in logical
/// pixels (`None` = unbounded, e.g. a pure `build()` without
/// a Runtime measure pass, which falls back to one column).
/// A zero `min_item_width` or gap is sanitized so the
/// denominator can never be zero; the result is also capped
/// by `child_count` at the call site when there are fewer
/// children than slots.
pub fn adaptive_grid_columns(
    available: Option<usize>,
    min_item_width: usize,
    gap: usize,
    max_columns: Option<usize>,
) -> usize {
    let available = match available {
        Some(value) if value > 0 => value,
        _ => return 1,
    };
    let denominator = min_item_width.saturating_add(gap).max(1);
    let mut columns = available.saturating_add(gap) / denominator;
    if columns == 0 {
        columns = 1;
    }
    if let Some(max) = max_columns {
        columns = columns.min(max.max(1));
    }
    columns.max(1)
}

/// Adaptive grid: packs children into rows whose column
/// count derives from the container's available width
/// (see [`adaptive_grid_columns`]), each cell flexing to an
/// equal share of its row.
///
/// Register under a stable [`WidgetKey`] (like
/// [`LayoutBuilder`](super::LayoutBuilder)): the Runtime
/// hands the measured allotment back on the next build, so
/// the rendered frame already uses the corrected column
/// count. Prefer `build_with_context`; pure `build()`
/// receives unbounded constraints and stacks one column.
pub struct AdaptiveGrid {
    key: WidgetKey,
    children: Vec<View>,
    min_item_width: usize,
    spacing_x: usize,
    spacing_y: usize,
    max_columns: Option<usize>,
}

impl AdaptiveGrid {
    pub fn new(key: WidgetKey) -> Self {
        Self {
            key,
            children: Vec::new(),
            min_item_width: 240,
            spacing_x: 16,
            spacing_y: 16,
            max_columns: None,
        }
    }

    /// Minimum logical width each cell prefers before the
    /// column count drops (default 240).
    pub fn min_item_width(mut self, width: usize) -> Self {
        self.min_item_width = width;
        self
    }

    /// Horizontal and vertical spacing between cells.
    pub fn spacing(mut self, horizontal: usize, vertical: usize) -> Self {
        self.spacing_x = horizontal;
        self.spacing_y = vertical;
        self
    }

    /// Hard cap on the column count regardless of width.
    pub fn max_columns(mut self, max: usize) -> Self {
        self.max_columns = Some(max);
        self
    }

    /// Adds a child (widget, `View`, or custom component).
    pub fn child(mut self, child: impl Widget) -> Self {
        self.children.push(child.build());
        self
    }

    /// Adds a collection of children, preserving order.
    pub fn children<W: Widget>(mut self, children: impl IntoIterator<Item = W>) -> Self {
        self.children
            .extend(children.into_iter().map(Widget::build));
        self
    }

    /// Adds a context-built child (stateful widgets).
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.children.push(child.build_with_context(ctx));
        self
    }

    fn layout(&self, constraints: &BoxConstraints) -> View {
        let total = self.children.len();
        if total == 0 {
            return Column::new().build();
        }
        let columns = adaptive_grid_columns(
            constraints.max_width,
            self.min_item_width,
            self.spacing_x,
            self.max_columns,
        )
        .min(total);
        let mut rows = Column::new().spacing(self.spacing_y).stretch();
        for chunk in self.children.chunks(columns) {
            let mut row = Row::new().spacing(self.spacing_x);
            for child in chunk {
                row = row.child(Expanded::new(child.clone()));
            }
            rows = rows.child(row);
        }
        rows.build()
    }

    /// Builds with unbounded constraints (no Runtime
    /// measure pass): stacks a single column.
    pub fn build(self) -> View {
        let view = self.layout(&BoxConstraints::unbounded());
        view.set_layout_builder_key(self.key)
    }

    /// Builds with the local constraints recorded for this
    /// key in the previous measure pass (or the
    /// viewport-derived fallback on the first build).
    pub fn build_with_context(self, ctx: &mut BuildContext) -> View {
        ctx.register_layout_builder(self.key.clone());
        let constraints = ctx
            .layout_constraints(&self.key)
            .unwrap_or_else(|| ctx.viewport_constraints());
        let view = self.layout(&constraints);
        view.set_layout_builder_key(self.key)
    }
}

impl Widget for AdaptiveGrid {
    fn build(self) -> View {
        AdaptiveGrid::build(self)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        AdaptiveGrid::build_with_context(self, ctx)
    }
}

/// Contain-fit size for a fixed aspect ratio `width/height`
/// inside the available rect: the largest rect with the
/// ratio that fits both bounds,
/// `width = min(available_width, available_height * r)`,
/// `height = width / r` (one correcting pass when rounding
/// would exceed the available height).
///
/// Sanitization (documented, never silent distortion):
/// non-finite or non-positive ratios fall back to `1.0`;
/// a zero available bound yields a zero dimension on that
/// axis; unbounded axes (`None`) do not constrain. Results
/// are whole logical pixels, rounded to nearest and clamped
/// to the available bounds so the box never overflows.
pub fn aspect_contain_size(
    available_width: Option<usize>,
    available_height: Option<usize>,
    ratio: f32,
) -> (usize, usize) {
    let ratio = if ratio.is_finite() && ratio > 0.0 {
        ratio
    } else {
        1.0
    };
    if available_width.is_none() && available_height.is_none() {
        // No finite rect exists to fit into.
        return (0, 0);
    }
    let width_bound = available_width.unwrap_or(usize::MAX) as f32;
    let height_bound = available_height.unwrap_or(usize::MAX) as f32;
    if width_bound <= 0.0 || height_bound <= 0.0 {
        return (0, 0);
    }
    let mut width = width_bound.min(height_bound * ratio).round();
    let mut height = (width / ratio).round();
    if height > height_bound {
        height = height_bound;
        width = (height * ratio).round().min(width_bound);
    }
    if width > width_bound {
        width = width_bound;
        height = (width / ratio).round().min(height_bound);
    }
    (width.max(0.0) as usize, height.max(0.0) as usize)
}

/// Aspect-ratio-preserving box (contain fit): reserves the
/// largest rect with `ratio = width/height` that fits the
/// container allotment in both axes, and sizes its child to
/// that rect. Graphical content keeps its proportions
/// instead of stretching to whatever rect the parent offers
/// (KDX-R0 §14: images, canvas and custom painters).
///
/// The child is sized *to* the reserved rect (via
/// [`Container`] width/height); painters that draw in their
/// own coordinate space should author against the rect they
/// receive. Cover/crop fitting remains the child's own
/// overflow policy, not this widget's.
///
/// Contain fit uses both allotment axes: inside a `Column`
/// the height allotment is the *remaining* space, so a ratio
/// box below tall siblings shrinks to that remainder (still
/// ratio-true, possibly a thin strip). Bound the height
/// budget explicitly (e.g. a fixed-height `SizedBox`) when
/// the box must keep a minimum height.
pub struct AspectRatio {
    key: WidgetKey,
    ratio: f32,
    child: Option<View>,
}

impl AspectRatio {
    /// `ratio` is `width / height`; invalid values sanitize
    /// to `1.0` (square) at construction.
    pub fn new(key: WidgetKey, ratio: f32) -> Self {
        Self {
            key,
            ratio: if ratio.is_finite() && ratio > 0.0 {
                ratio
            } else {
                1.0
            },
            child: None,
        }
    }

    /// Sets the child; a second `child` replaces it.
    pub fn child(mut self, child: impl Widget) -> Self {
        self.child = Some(child.build());
        self
    }

    /// Sets a context-built child.
    pub fn child_ctx(mut self, ctx: &mut BuildContext, child: impl CtxWidget) -> Self {
        self.child = Some(child.build_with_context(ctx));
        self
    }

    fn layout(&self, constraints: &BoxConstraints) -> View {
        let child = self.child.clone().unwrap_or_else(|| Column::new().build());
        if constraints.max_width.is_none() && constraints.max_height.is_none() {
            // No finite rect to fit into (pure `build()`):
            // the child keeps its natural size.
            return child;
        }
        let (width, height) =
            aspect_contain_size(constraints.max_width, constraints.max_height, self.ratio);
        Container::new()
            .width(width)
            .height(height)
            .child(child)
            .build()
    }

    /// Builds with unbounded constraints: the child keeps
    /// its natural size (no rect to fit into).
    pub fn build(self) -> View {
        let view = self.layout(&BoxConstraints::unbounded());
        view.set_layout_builder_key(self.key)
    }

    pub fn build_with_context(self, ctx: &mut BuildContext) -> View {
        ctx.register_layout_builder(self.key.clone());
        let constraints = ctx
            .layout_constraints(&self.key)
            .unwrap_or_else(|| ctx.viewport_constraints());
        let view = self.layout(&constraints);
        view.set_layout_builder_key(self.key)
    }
}

impl Widget for AspectRatio {
    fn build(self) -> View {
        AspectRatio::build(self)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        AspectRatio::build_with_context(self, ctx)
    }
}

/// Container-relative variant switch (KDX-R0.3 minimal
/// primitive): mounts exactly one of the supplied variants,
/// chosen by classifying the container's own constraints
/// (not the window viewport) with [`classify_container`].
///
/// Precedence, deterministic:
/// 1. `short` — when the height class is `Compact` and a
///    short variant was supplied (short windows reflow
///    vertically regardless of width).
/// 2. The variant of the container's width class.
/// 3. Fallback toward lower classes (expanded → medium →
///    compact), then any supplied variant.
///
/// State note: variants are distinct subtrees; swapping
/// between them unmounts the previous one (its keyed state
/// is collected by the usual GC) and mounts the new one.
/// Application/controller state held outside the variants
/// (signals claimed by the application) survives the swap;
/// state claimed *inside* a variant does not — hoist shared
/// state with the application key scope when it must
/// survive resizing (KDX-R0 §19).
pub struct Responsive {
    key: WidgetKey,
    width_breakpoints: Breakpoints,
    height_breakpoints: HeightBreakpoints,
    compact: Option<View>,
    medium: Option<View>,
    expanded: Option<View>,
    short: Option<View>,
}

impl Responsive {
    pub fn new(key: WidgetKey) -> Self {
        Self {
            key,
            width_breakpoints: Breakpoints::default(),
            height_breakpoints: HeightBreakpoints::default(),
            compact: None,
            medium: None,
            expanded: None,
            short: None,
        }
    }

    pub fn breakpoints(mut self, breakpoints: Breakpoints) -> Self {
        self.width_breakpoints = breakpoints;
        self
    }

    pub fn height_breakpoints(mut self, breakpoints: HeightBreakpoints) -> Self {
        self.height_breakpoints = breakpoints;
        self
    }

    /// Variant for compact-width containers.
    pub fn compact(mut self, variant: impl Widget) -> Self {
        self.compact = Some(variant.build());
        self
    }

    /// Variant for medium-width containers.
    pub fn medium(mut self, variant: impl Widget) -> Self {
        self.medium = Some(variant.build());
        self
    }

    /// Variant for expanded-width containers.
    pub fn expanded(mut self, variant: impl Widget) -> Self {
        self.expanded = Some(variant.build());
        self
    }

    /// Variant for compact-height containers (wins over the
    /// width variant when supplied).
    pub fn short(mut self, variant: impl Widget) -> Self {
        self.short = Some(variant.build());
        self
    }

    /// Context-built compact variant.
    pub fn compact_ctx(mut self, ctx: &mut BuildContext, variant: impl CtxWidget) -> Self {
        self.compact = Some(variant.build_with_context(ctx));
        self
    }

    /// Context-built medium variant.
    pub fn medium_ctx(mut self, ctx: &mut BuildContext, variant: impl CtxWidget) -> Self {
        self.medium = Some(variant.build_with_context(ctx));
        self
    }

    /// Context-built expanded variant.
    pub fn expanded_ctx(mut self, ctx: &mut BuildContext, variant: impl CtxWidget) -> Self {
        self.expanded = Some(variant.build_with_context(ctx));
        self
    }

    /// Context-built short-height variant.
    pub fn short_ctx(mut self, ctx: &mut BuildContext, variant: impl CtxWidget) -> Self {
        self.short = Some(variant.build_with_context(ctx));
        self
    }

    fn pick(&self, classes: &SizeClasses) -> View {
        self.pick_named(classes).1
    }

    /// The precedence core of [`Responsive::pick`], named so
    /// tests can assert the chosen branch without inspecting
    /// the built view tree.
    fn pick_named(&self, classes: &SizeClasses) -> (&'static str, View) {
        if classes.height == super::responsive::HeightClass::Compact
            && let Some(short) = &self.short
        {
            return ("short", short.clone());
        }
        let by_class = [
            ("compact", &self.compact),
            ("medium", &self.medium),
            ("expanded", &self.expanded),
        ];
        let start = match classes.width {
            SizeClass::Compact => 0,
            SizeClass::Medium => 1,
            SizeClass::Expanded => 2,
        };
        // Exact class first, then fall back toward lower
        // classes, then toward higher ones (nearest wins).
        for offset in [0usize, 1, 2] {
            if offset == 0 {
                if let Some(view) = by_class[start].1 {
                    return (by_class[start].0, view.clone());
                }
                continue;
            }
            if start >= offset
                && let Some(view) = by_class[start - offset].1
            {
                return (by_class[start - offset].0, view.clone());
            }
            if start + offset < by_class.len()
                && let Some(view) = by_class[start + offset].1
            {
                return (by_class[start + offset].0, view.clone());
            }
        }
        if let Some(short) = &self.short {
            return ("short", short.clone());
        }
        ("empty", Column::new().build())
    }

    fn layout(&self, constraints: &BoxConstraints) -> View {
        let classes = classify_container(
            constraints,
            &self.width_breakpoints,
            &self.height_breakpoints,
        );
        self.pick(&classes)
    }

    /// Builds with unbounded constraints: the expanded
    /// variant (or the nearest supplied fallback) mounts.
    pub fn build(self) -> View {
        let view = self.layout(&BoxConstraints::unbounded());
        view.set_layout_builder_key(self.key)
    }

    pub fn build_with_context(self, ctx: &mut BuildContext) -> View {
        ctx.register_layout_builder(self.key.clone());
        let constraints = ctx
            .layout_constraints(&self.key)
            .unwrap_or_else(|| ctx.viewport_constraints());
        let view = self.layout(&constraints);
        view.set_layout_builder_key(self.key)
    }
}

impl Widget for Responsive {
    fn build(self) -> View {
        Responsive::build(self)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        Responsive::build_with_context(self, ctx)
    }
}

#[cfg(test)]
mod kdx_r0_adaptive_tests {
    use super::super::{Text, responsive::HeightClass};
    use super::*;

    #[test]
    fn grid_columns_follow_the_documented_formula() {
        // (available + gap) / (min + gap), at least 1.
        assert_eq!(adaptive_grid_columns(Some(1225), 240, 16, None), 4);
        assert_eq!(adaptive_grid_columns(Some(906), 240, 16, None), 3);
        assert_eq!(adaptive_grid_columns(Some(608), 240, 16, None), 2);
        assert_eq!(adaptive_grid_columns(Some(320), 240, 16, None), 1);
        assert_eq!(adaptive_grid_columns(Some(240), 240, 16, None), 1);
        assert_eq!(adaptive_grid_columns(Some(239), 240, 16, None), 1);
        assert_eq!(adaptive_grid_columns(Some(496), 240, 16, None), 2);
        assert_eq!(adaptive_grid_columns(None, 240, 16, None), 1);
        assert_eq!(adaptive_grid_columns(Some(0), 240, 16, None), 1);
        assert_eq!(adaptive_grid_columns(Some(5000), 240, 16, Some(5)), 5);
        assert_eq!(adaptive_grid_columns(Some(5000), 240, 16, Some(0)), 1);
        assert_eq!(adaptive_grid_columns(Some(100), 0, 0, None), 100);
    }

    #[test]
    fn aspect_contain_fits_both_axes() {
        assert_eq!(aspect_contain_size(Some(800), Some(600), 2.0), (800, 400));
        assert_eq!(aspect_contain_size(Some(800), Some(300), 2.0), (600, 300));
        assert_eq!(aspect_contain_size(Some(700), Some(700), 1.0), (700, 700));
        assert_eq!(aspect_contain_size(Some(390), Some(844), 0.5), (390, 780));
        assert_eq!(
            aspect_contain_size(Some(100), Some(100), 16.0 / 9.0),
            (100, 56)
        );
        assert_eq!(aspect_contain_size(None, Some(200), 2.0), (400, 200));
        assert_eq!(aspect_contain_size(Some(300), None, 2.0), (300, 150));
    }

    #[test]
    fn aspect_contain_sanitizes_invalid_inputs() {
        assert_eq!(aspect_contain_size(None, None, 1.0), (0, 0));
        assert_eq!(aspect_contain_size(Some(0), Some(100), 1.0), (0, 0));
        assert_eq!(aspect_contain_size(Some(100), Some(0), 1.0), (0, 0));
        assert_eq!(
            aspect_contain_size(Some(100), Some(100), f32::NAN),
            (100, 100)
        );
        assert_eq!(aspect_contain_size(Some(100), Some(100), -1.0), (100, 100));
        assert_eq!(aspect_contain_size(Some(100), Some(100), 0.0), (100, 100));
    }

    #[test]
    fn responsive_precedence_short_height_wins_then_nearest_width() {
        let responsive = Responsive::new(WidgetKey::new("t", "r"))
            .compact(Text::new("compact"))
            .expanded(Text::new("expanded"))
            .short(Text::new("short"));
        let short_wide = crate::BoxConstraints {
            min_width: 0,
            max_width: Some(1200),
            min_height: 0,
            max_height: Some(300),
        };
        let classes = classify_container(
            &short_wide,
            &Breakpoints::default(),
            &HeightBreakpoints::default(),
        );
        assert_eq!(classes.height, HeightClass::Compact);
        assert_eq!(responsive.pick_named(&classes).0, "short");

        let responsive2 = Responsive::new(WidgetKey::new("t", "r2"))
            .compact(Text::new("compact"))
            .expanded(Text::new("expanded"));
        let medium = crate::BoxConstraints {
            min_width: 0,
            max_width: Some(700),
            min_height: 0,
            max_height: Some(900),
        };
        let classes = classify_container(
            &medium,
            &Breakpoints::default(),
            &HeightBreakpoints::default(),
        );
        assert_eq!(classes.width, SizeClass::Medium);
        assert_eq!(
            responsive2.pick_named(&classes).0,
            "compact",
            "medium width falls back to the nearest lower variant"
        );

        let wide = crate::BoxConstraints {
            min_width: 0,
            max_width: Some(1400),
            min_height: 0,
            max_height: Some(900),
        };
        let classes = classify_container(
            &wide,
            &Breakpoints::default(),
            &HeightBreakpoints::default(),
        );
        assert_eq!(responsive2.pick_named(&classes).0, "expanded");
    }
}
