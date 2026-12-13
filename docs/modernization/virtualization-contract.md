# Virtualization Contract (Phase M05.3)

Status: **fixed-extent virtualization implemented and measured**;
variable extents are specified with an explicit implementation plan
below, not implemented.

## Current contract (implemented)

`VirtualList` constructs only the visible window plus bounded
overscan (default 2 rows per side). The visible range is computed
arithmetically (`visible_range`: offset / row_height with
saturating clamps) — never by constructing or scanning items.
Content extent is `item_count * item_height` exactly, because every
extent is fixed by the caller.

Measured with an item-factory counter (see tests): a 100,000-item
list constructs only the window (viewport rows + overscan) at any
offset, including programmatic jumps to the middle/end, and the
last item is reachable exactly at `max_offset`.

M05.4 acceptance measurements (400 px viewport, 40 px rows,
overscan 2, debug profile on the development machine): initial
construction is 12 items and a jump to the middle constructs
exactly 14 more (window `[first, first+14)`) at 1,000, 10,000 and
100,000 items alike — construction is proportional to the window,
never to the collection — with one root build per jump
(~0.4–0.6 ms build duration in that debug configuration; layout,
composition and presentation costs are separate and not claimed
here). A 40 px in-window wheel step that crosses a row boundary
rebuilds the shifted window (also 14 constructions); steps that
keep the same window rebuild nothing. `removed_above` anchoring
shifts the stored offset by exactly the removed rows (tested
symmetric to `inserted_above`).

Item lifecycle (existing M04 transactional ownership):

- Row state is claimed by explicit item keys chosen by the builder
  (`ctx.claimed_keys` diff per row is absorbed into the list state).
- `StateRetention::VisibleOnly` releases off-window state;
  `Bounded(n)` keeps at most `n` off-window entries (LRU by build
  tick); `KeepVisited` (default, historical compatibility) retains
  everything visited while the list lives — documented here because
  it is unbounded by design. Prefer `Bounded` for long lists.
- Removed items are released via the explicit
  `.removed_item_keys([...])` consumer contract in the following
  build; without `item_key`, cleanup is by retention policy only.
- Temporarily unmounted (off-window) items under `Bounded` may be
  evicted and reinitialize on return; permanently removed items
  release through the removed-keys contract or policy eviction.

## ADR-021: Anchoring for fixed extents

Numeric offset alone is **not** anchoring. The list therefore
accepts explicit structural reports for the build in which they
happen: `.inserted_above(n)` / `.removed_above(n)` (items added or
removed strictly above the visible window). The effective offset
for that build shifts by `n * item_height` in the compensating
direction, so the previously first-visible item stays first-visible;
the runtime applies the same adjustment to the stored offset at
commit. Without a report, content above the viewport shifting under
a preserved numeric offset is the documented behavior (the anchor
item visibly moves). When the anchor item itself is removed, the
list falls back to the clamped numeric offset of the next item.

## Variable extents — deferred plan (not implemented)

Variable item heights are **not** supported by `VirtualList` today;
claiming exact extents from estimates would be incorrect. The
concrete plan when undertaken:

1. `estimated_height` per item (caller-supplied average) for total
   extent estimation and scrollbar thumb sizing only.
2. Measured extents cached per explicit item key after first
   render (build-time claimed keys), with a bounded LRU cache and
   density/typography invalidation.
3. Prefix-sum index over measured-or-estimated extents, rebuilt
   incrementally on measurement changes (Fenwick tree), giving
   O(log n) offset→index and index→offset lookups — no full scans
   on scroll updates.
4. Window construction from the index; extent corrections above
   the viewport adjust the offset through the same
   inserted/removed-above anchoring channel as ADR-021.
5. Scrollbar/metrics report estimated extents as such until every
   item has been measured at least once.

Until then, fixed-extent lists are the supported virtualization
contract; horizontal virtualization shares the same arithmetic on
the horizontal axis once a horizontal list widget is introduced
(deferred with variable extents, same plan).
