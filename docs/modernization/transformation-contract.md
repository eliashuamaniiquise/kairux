# Transformation Contract (Phase M06.2)

Status: **implemented** for CPU and Vulkan backends, Android
native presentation included. Subtree render transformations
affect painted geometry, clipping and hit testing without
touching layout.

## ADR-T1: Render transformation is layout-transparent

`Content::Transform { transform, origin, child }` measures and
arranges exactly like its child (same constraints minus the
node's padding inset, same arranged rect — `arrange_root` and
`arrange` propagate the allotment so allotment-dependent
children such as `ScrollView` behave as unwrapped). Changing
only a transform therefore never re-measures: the layout
fingerprint excludes transform values (cached measurements are
reused), while the paint fingerprint includes them (repaint is
forced). Layout geometry and transformed visual geometry are
distinct spaces everywhere below.

## ADR-T2: Matrix convention and composition

`Transform2D` (existing, reused unchanged) stores row-major
`x' = a*x + c*y + e`, `y' = b*x + d*y + f` in logical pixels,
y-down (positive rotation is clockwise on screen, radians).
`concat(self, other)` composes `self ∘ other` (other applies
first). The compositor accumulates one layout→device affine
per subtree: page/scroll translations are layout-space, and a
`Transform` node composes
`T(node_origin_layout) ∘ T(origin) ∘ L ∘ T(-origin) ∘ T(-node_origin_layout)`
around its resolved origin. Fills and shadows under a
non-identity accumulation emit as transformed `DrawPath`s
(gradient endpoints mapped, as Canvas already did); text and
images carry the accumulated transform on their commands and
executors map glyph/image geometry by it (CPU: inverse
sampling; GPU: transformed quad corners, local attributes
unchanged for SDF/corner tests). All pipelines cull nothing,
so negative scales (mirroring) render correctly.

Widget setters compose in call order (first setter applies
first to points). Non-finite setter input resolves to identity
at composition. A singular (zero-determinant) accumulation
paints nothing, registers no hit/detector/scroll areas and
hit-tests nothing — no arbitrary hits from invisible geometry.

## ADR-T3: Transform origin

`TransformOrigin::{TopLeft, Center (default), BottomRight,
Fractional{x,y}, Point{x,y}}` resolves against the node's
arranged layout rect (never transformed bounds), so nested
transforms keep each node's local origin semantics. Fractional
components may leave `[0,1]`; non-finite components resolve to
0. `ui!` accepts `origin:` verbatim.

## ADR-T4: Clipping

Ancestor layout clips stay authoritative in layout space for
paint culling (with a transformed-disjoint exception: painting
proceeds and device clips decide). Device-space clips under a
transform emit `PushTransformedClip { rect, transform }` —
exact inverse-tested rectangles on both backends — replacing
the axis `PushClip`. Scroll viewport clips use the same path
with the viewport rect in the scroll node's space. No
axis-aligned approximation is substituted for exact clips;
overflow beyond the layout rect is clipped only by real clips,
never by the layout rect itself (the Transform passthrough
pushes no clip).

## ADR-T5: Hit testing, capture and gestures

Hit/detector/scroll/text areas registered under a transform
store the layout-space clip plus the device→layout inverse.
Queries broad-phase on the clip (scroll areas also on a stored
device AABB) and exact-test by inverse-mapping the point —
rotated bounds are never the hit shape. Singular transforms
register nothing. Pointer capture, arena arbitration and
public `GestureEvent` coordinates remain in untransformed
logical space (no unit change); transformed sliders/buttons
receive identical capture semantics. Arena-loss `Cancel`
delivery (ADR-023) is unchanged under transforms.

## ADR-T6: Scroll composition

Scroll offsets live in layout space and compose underneath
ancestor transforms: a `ScrollView` inside a `Transform`
scrolls along its layout axis, its viewport clip transforms
exactly, and its `ScrollArea` hit-tests by inverse mapping.
Transforming the scroll content itself is identical (the
accumulation applies to the scrolled subtree). Axis
interpretation of drags/wheel remains layout-axis based;
rotated scroll *containers* therefore scroll along their
layout axis, which renders rotated — documented behavior, no
transformed-axis input remapping.

## ADR-T7: CustomPaint geometry (LAY-15)

`PaintSink::local_bounds()` returns the authoritative resolved
content rect (arranged size minus padding, origin at content
top-left) in local logical pixels; the compositor sets it for
every `Custom` node. The default for other sinks is the empty
rect (backward compatible). Canvas text under a transform now
emits exact transformed runs (`DrawText` at local position
with the full canvas transform) instead of the former
position-map + font-scale approximation; rects already routed
through `DrawPath`. Custom paint inside a transformed subtree
inherits the accumulation via canvas premultiplication.

## ADR-T8: Damage and caching

Since M06.3, damage bounds are device-space: each node's
layout rect is mapped by the accumulated transform (the same
composition the compositor applies), expanded by its effect
margin scaled by the transform's row norms, and rounded
outward. Finite transforms — rotation, scale, reflection —
therefore keep local damage and may execute partially on CPU;
only non-finite matrices take the full-damage fallback.
Transformed *clips* still block GPU partial execution (stencil
state is rebuilt per frame) but not CPU partial. Paint
fingerprints and command hashes include transform bits, so
transform-only changes repaint and never reuse incompatible
retained resources. Layout fingerprints exclude transforms
(ADR-T1), so glyph/vector caches keyed on geometry-independent
data are not invalidated by transform changes.

## Shadows under transforms

Elevation shadows stay soft under transforms (M06.6). For a
pure translation the compositor still emits the native
analytic `DrawShadow` with the rect moved. Under rotation,
scale or mirror — where the analytic path cannot follow —
it rasterizes the expanded silhouette into its own layer
and Gaussian-blurs it (sigma 0.6*depth, the in-layer shadow
precedent in both backends) before the card fill paints
over the center. Damage budgeting reserves the matching
extent (`effect_margin`: expanded silhouette fringe plus
3*sigma). Regression coverage:
`transformed_elevation_shadow_falls_off_gradually` (CPU),
`transformed_elevation_shadow_is_soft_on_gpu` (Vulkan),
and `transformed_shadow_shrink_leaves_no_stale_fringe`
(Partial damage covers the whole fringe).

## Evidence

- `tests/transforms.rs`: translation (incl. negative), 90°
  rotation extents, center scale growth, mirror, singular
  invisibility/non-hit, nested composition, inverse-transform
  button hits (axis point hits, layout-only point misses),
  state preservation across transform changes, scroll inside a
  transform, CustomPaint local bounds, `ui!` Transform,
  gesture-pan-driven scale, AnimatedTranslation negatives.
- CPU/Vulkan parity test renders the same transformed scene on
  both backends within documented tolerances.
- Android (POCO, native Vulkan): Gallery Layout transform
  section renders rotated/scaled/translated boxes and a
  rotated button that receives taps; HOME/HOT cycles preserve
  the transformed scene. Simultaneous multi-touch pinch was
  not exercised on device (ADB is sequential); collective
  scale recognition remains synthetic-sequence evidence.
