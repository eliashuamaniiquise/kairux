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

use std::collections::{HashMap, VecDeque};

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
    /// Captures the skeleton and its estimated byte size
    /// (node structs + text-position pairs, KPA-01B byte
    /// budget accounting).
    pub(crate) fn capture(layout: &Layout<'_>) -> (Self, usize) {
        let mut bytes = size_of::<Self>()
            + layout.text_positions.len() * size_of::<(usize, f32)>();
        let mut children = Vec::with_capacity(layout.children.len());
        for (_, _, child) in &layout.children {
            let (captured, child_bytes) = Self::capture(child);
            bytes += child_bytes;
            children.push(captured);
        }
        (
            Self {
                width: layout.width,
                height: layout.height,
                axis: layout.axis,
                children,
                text_positions: layout.text_positions.clone(),
                measured_width: layout.measured_width,
                measured_height: layout.measured_height,
                safe_pad: layout.safe_pad,
                baseline: layout.baseline,
                local_constraints: layout.local_constraints,
            },
            bytes,
        )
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
    map: HashMap<LayoutCacheKey, (CachedLayout, usize)>,
    /// Insertion order for batch eviction (KPA-01B).
    order: VecDeque<LayoutCacheKey>,
    used_bytes: usize,
    pub(crate) hits: u64,
    pub(crate) misses: u64,
}

/// Retention bounds for skeletons (KPA-01B): entry count and
/// estimated bytes, oldest-first batch eviction. The former
/// clear-all at 1024 entries thrashed on trees larger than
/// the cap (a 10k-row tree re-measured everything every
/// frame, ~53 ms). Hybrid bounds: wide trees are entry-bound,
/// deep trees are byte-bound (their skeletons duplicate
/// descendant structure per level until skeleton sharing
/// lands in KPA-03 — measured ~60 MB at depth 1000, which
/// the byte cap tolerates but bounds).
const MAX_ENTRIES: usize = 16384;
const MAX_BYTES: usize = 64 * 1024 * 1024;

impl LayoutCache {
    pub(crate) fn get(&mut self, key: LayoutCacheKey) -> Option<&CachedLayout> {
        match self.map.get(&key) {
            Some((cached, _)) => {
                self.hits += 1;
                Some(cached)
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }

    pub(crate) fn insert(&mut self, key: LayoutCacheKey, cached: CachedLayout, bytes: usize) {
        if bytes > MAX_BYTES {
            return;
        }
        if let Some((_, old_bytes)) = self.map.remove(&key) {
            self.used_bytes -= old_bytes;
        } else {
            self.order.push_back(key);
        }
        while self.used_bytes + bytes > MAX_BYTES || self.map.len() >= MAX_ENTRIES {
            match self.order.pop_front() {
                Some(oldest) => {
                    if let Some((_, evicted_bytes)) = self.map.remove(&oldest) {
                        self.used_bytes -= evicted_bytes;
                    }
                }
                None => break,
            }
        }
        self.used_bytes += bytes;
        self.map.insert(key, (cached, bytes));
    }

    pub(crate) fn entries(&self) -> usize {
        self.map.len()
    }

    pub(crate) fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
        self.used_bytes = 0;
        self.hits = 0;
        self.misses = 0;
    }
}
