//! Owned layout-measure cache (Phase 06B incremental layout).
//!
//! A `Layout` borrows its `View`, so it cannot outlive the
//! tree that produced it. What *can* be retained between
//! frames is the measured skeleton: sizes, axis, child
//! structure and text positions (all owned). On a hit the
//! skeleton is re-bound to the new tree's `View` nodes by
//! structural walk — child order and kinds are guaranteed
//! identical because the cache key is the subtree hash
//! (see `View::layout_hash`). Subtrees containing Custom
//! paint are never cached (their `measure()` cannot be
//! hashed), and the whole cache is bypassable for the
//! full-reference path (`Frame::set_layout_cache_enabled`).

use std::collections::HashMap;

use crate::Content;
use crate::core::Axis;

use super::layout::Layout;

#[derive(Clone)]
pub(crate) struct CachedLayout {
    width: usize,
    height: usize,
    axis: Option<Axis>,
    children: Vec<CachedLayout>,
    text_positions: Vec<(usize, f32)>,
    measured_width: usize,
    measured_height: usize,
    safe_pad: (usize, usize, usize, usize),
    baseline: usize,
    local_constraints: crate::BoxConstraints,
}

/// Cache key: (subtree hash, available width, font
/// generation, density bits, height-bound bits, safe
/// insets bits). The height bound and safe insets join
/// the key in Phase 07H.2 because both can change
/// measured sizes.
pub(crate) type LayoutCacheKey = (u64, u64, u64, u64, u32, u64, u64, u64);

impl CachedLayout {
    pub(crate) fn capture(layout: &Layout<'_>) -> Self {
        Self {
            width: layout.width,
            height: layout.height,
            axis: layout.axis,
            children: layout
                .children
                .iter()
                .map(|(_, _, child)| Self::capture(child))
                .collect(),
            text_positions: layout.text_positions.clone(),
            measured_width: layout.measured_width,
            measured_height: layout.measured_height,
            safe_pad: layout.safe_pad,
            baseline: layout.baseline,
            local_constraints: layout.local_constraints,
        }
    }

    pub(crate) fn restore<'a>(&self, view: &'a crate::View) -> Layout<'a> {
        let children_views = child_views(view);
        debug_assert_eq!(children_views.len(), self.children.len());
        Layout {
            view,
            axis: self.axis,
            width: self.width,
            height: self.height,
            children: children_views
                .into_iter()
                .zip(self.children.iter())
                .map(|(child_view, cached)| (0, 0, cached.restore(child_view)))
                .collect(),
            text_positions: self.text_positions.clone(),
            measured_width: self.measured_width,
            measured_height: self.measured_height,
            safe_pad: self.safe_pad,
            baseline: self.baseline,
            local_constraints: self.local_constraints,
        }
    }
}

fn child_views(view: &crate::View) -> Vec<&crate::View> {
    match &view.content {
        Content::Stack(_, children) => children.iter().collect(),
        Content::Scroll { child, .. } | Content::Reveal(_, child) => vec![child.as_ref()],
        Content::Box { child, .. }
        | Content::SafeArea { child, .. }
        | Content::Transform { child, .. } => vec![child.as_ref()],
        _ => Vec::new(),
    }
}

/// Bounded content-addressed cache: (subtree hash,
/// available width, font generation, density bits,
/// height bound, safe insets) -> measured skeleton.
/// Density is part of the key because measured text
/// widths are taken at presentation density.
#[derive(Default)]
pub(crate) struct LayoutCache {
    map: HashMap<LayoutCacheKey, CachedLayout>,
    pub(crate) hits: u64,
    pub(crate) misses: u64,
}

const MAX_ENTRIES: usize = 1024;

impl LayoutCache {
    pub(crate) fn get(&mut self, key: LayoutCacheKey) -> Option<&CachedLayout> {
        match self.map.get(&key) {
            Some(cached) => {
                self.hits += 1;
                Some(cached)
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }

    pub(crate) fn insert(&mut self, key: LayoutCacheKey, cached: CachedLayout) {
        if self.map.len() >= MAX_ENTRIES && !self.map.contains_key(&key) {
            self.map.clear();
        }
        self.map.insert(key, cached);
    }

    pub(crate) fn entries(&self) -> usize {
        self.map.len()
    }

    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.hits = 0;
        self.misses = 0;
    }
}
