# Presentation Contract (Phase M06.1)

Status: **implemented** for Linux/X11 and Android hosts with the
GPU backend. CPU-mirror presentation remains the fallback when no
native surface is attached. This contract separates *rendering*
(which backend executes draw commands) from *presentation* (how
finished pixels reach the native window).

## ADR-P1: Rendering backend vs presentation path are independent axes

- The **rendering backend** (CPU or Vulkan) executes the retained
  display list. `BackendPreference::{Auto, Cpu, Gpu}` selects it
  (Auto falls back once, loudly, at startup or on first
  unsupported scene — never per frame, never silently).
- The **presentation path** is selected per native surface:
  - `PresentMode::Native` — frames render into (or copy into)
    swapchain images and `vkQueuePresentKHR` displays them.
  - `PresentMode::CpuMirror` — the GPU renders offscreen, results
    are read back into the CPU mirror (`readback`), and the host
    blits the mirror into `ANativeWindow` (Android) or the X
    drawable (Linux).
- Diagnostics report both axes independently (`gpu_info()`:
  backend/device, `present_mode`, swapchain image count,
  recreations, acquire/present durations, readback count and
  duration, last error, fallback reason). Device identification
  alone never implies native presentation.

Selection conditions (Android host): native attach is attempted
when the effective backend is GPU — explicit `Gpu`, or `Auto`
resolved to GPU (M06.1). Explicit `Cpu` never attaches. Attach
failure (no WSI extensions, queue cannot present, surface query
or swapchain creation failure) keeps the mirror path with the
backend unchanged; the attempt is logged (`gpu attach:
attached=…`). Linux attaches its Xlib surface whenever the GPU
backend is created with one.

## ADR-P2: Surface ownership

The host owns the native window reference for the whole attach
period. The `VkSurfaceKHR` is created from it, owned by the
swapchain, and destroyed with the swapchain. On window
destruction the host calls `clear_native_surface()` **before**
releasing its `ANativeWindow` reference (Android
`cb_window_destroyed`; X11 `DestroyNotify` equivalent), which
idles the device, destroys swapchain-bound framebuffers, then
drops swapchain, present passes and present scratch. Offscreen
resources and caches are surface-independent and survive.
Failed attaches destroy the created surface on every error
branch; no partial attach is observable (`set_native_surface`
returns false and the mirror path remains).

## ADR-P3: Swapchain lifecycle

- Created at attach from queried capabilities (format,
  FIFO-preferred present mode, clamped extent); image usage is
  `COLOR_ATTACHMENT` plus `TRANSFER_DST`/`TRANSFER_SRC` only
  when the surface reports them — unsupported usage is never
  required.
- `swapchain_dirty` (set by resize, `VK_SUBOPTIMAL_KHR`,
  `VK_ERROR_OUT_OF_DATE_KHR`, or other present results) triggers
  recreation at the next frame submission, reusing the same
  device and queue. Recreation destroys the old generation only
  after device idle (REN-04 discipline below) and rebuilds
  text framebuffers bound to swapchain views.
- A zero-sized extent never creates a swapchain; frames defer
  until a valid extent arrives. Suspension detaches via window
  destruction; resume re-attaches on the new window. The device
  and instance are not recreated for surface changes.

## ADR-P4: Frame synchronization (REN-04 discipline, preserved)

Two frame slots rotate per presented frame. Shared presentation
resources (vertex/index buffers, descriptor sets, atlas pages)
are retired `frame+3` style and only freed after the relevant
submission fence signals; `idle()` precedes target/swapchain
recreation and cache drains. Acquire waits on the slot's image
semaphore fence pattern in `execute_present`; present waits on
the render-finished semaphore of the exact image slot. No
unsynchronized multi-frame access exists; throughput work
belongs to M06.4.

## ADR-P5: Error propagation and recovery classes (REN-03)

- Recoverable by swapchain recreation: `OUT_OF_DATE`,
  `SUBOPTIMAL`, resize/extent changes.
- Recoverable by surface recreation (host re-attach):
  `SURFACE_LOST` — surfaced via `swapchain_dirty` and the next
  attach attempt.
- Deferred to next `execute` (fallback-eligible under `Auto`):
  device-lost and OOM-class present/readback failures
  (`deferred_error`, REN-03). Under explicit `Gpu` they surface
  as frame errors instead of silently converting to CPU.
- Presentation failures are never discarded: they increment
  stats, set `last_error`, and either recreate (above) or
  defer. A failure while idle cannot be stranded silently —
  the next frame's execute path surfaces it, and diagnostics
  retain it meanwhile.

## ADR-P6: Same-geometry resize is a no-op (HOT-resume defect)

The Android HOME → HOT-resume blank surface (recorded as an M06
handoff in M05) had this root cause, confirmed on device:
lifecycle callbacks replay same-size resizes after resume;
`GpuBackend::resize_*` unconditionally recreated the color
target and reset the CPU mirror to the background
(`mirror_valid = true`), while the Frame — correctly — reused
the previous frame without re-executing (identical paint key,
zero damage), so the next present blitted pure background
(pixel census: 0 non-background pixels in the first 200k after
resume vs 64,860 cold). The BufferQueue log lines initially
blamed were another process's surface, not the host's.

Fix: GPU backend resizes are no-ops when physical dimensions
and density are unchanged and a target exists — the same
contract `Surface::resize_checked` (CPU) already had. Regression
test: `gpu_same_size_resize_keeps_mirror_after_reused_frame`
(fails pre-fix, passes post-fix). Validated on the POCO device:
three HOME/HOT cycles keep content visible under both mirror
and native presentation.

## Retained rendering and damage (Phase M06.3)

### ADR-R1: Command ownership and reuse

The compositor emits one `DrawCommand` list per executed frame;
the Frame retains an owned clone (`OwnedDrawCommand`) of the last
executed list, bounded by count (100,000) and estimated bytes
(8 MiB, text/path payload included). Over-budget scenes drop
retention (counted in `retained_evictions`) and therefore cannot
reuse or partially repaint on the next frame. Retention is a
bounded diagnostics/reference store: execution reuse is proven
by counters, not by the presence of stored commands.

### ADR-R2: Execution plans (requested vs executed)

- `reuse` — paint key (layout/paint fingerprints, font
  generation, pressed id, scroll hash, inspector key) unchanged,
  zero damage, no custom paint, backend retains pixels. The
  compositor walk and backend execution are skipped entirely;
  hit/detector/semantics/scroll registrations from the previous
  frame remain exact and are kept.
- `partial` — local damage over retained pixels with a valid
  previous frame. CPU replays only commands whose conservative
  device bounds intersect a damage rect (structural commands
  always run; nothing inside layers/masks is skipped). GPU
  native-present repaints the damage bounding box on the
  persistent target under scissor and presents from it.
- `full` — the reference path. Gates that downgrade a request
  (custom paint, scroll offsets, backdrop, GPU transformed
  clips, excessive damage, backend without partial support,
  execution-error fallback) are reported in `fallback_reason`;
  `executed_plan` never claims partial/reuse that did not run.

### ADR-R3: Damage semantics

Damage is the union of previous and current *effective* bounds
per node identity: layout rects mapped by accumulated
transforms to device space, expanded by effect margins
(elevation, layer blur/shadow spread, backdrop sigma, text
fringe) scaled by transform row norms, rounded outward, and
clipped to the surface. Removed nodes damage their previous
bounds; inserted/moved nodes damage both. Empty clipped rects
(off-screen-only changes) are dropped, so invisible changes
reuse instead of degrading to a silent full pass. More than 8
merged regions or over 50% viewport coverage escalates to full
damage. Non-finite transforms and scroll-offset changes take
the full-damage fallback. Scroll remainders are deliberately
not partial: displacement of clipped content cannot be bounded
by node rects alone today.

### ADR-R4: Partial execution contracts

CPU partial (per damage rect): clear only the rect, then replay
the full command sequence clipped to it, skipping draws proven
disjoint by `command_device_bounds`. Underlay reconstruction is
therefore exact for translucent overlaps; output must equal a
fresh full render pixel-for-pixel. GPU partial: persistent
target loads previous pixels, the damage bounding box is the
rasterization scissor, and the persistent target is then copied
to the acquired swapchain image (swapchain images themselves
never carry retained contents). GPU recording still scans all
commands (prep/planner), so GPU counters report zero skipped —
no avoided work is claimed there.

### ADR-R5: Render-target validity

`render_target_generation` increments when retained pixels are
invalidated: surface resize (CPU/GPU), persistent-target
destroy/rebuild, partial-execution errors. Same-geometry resize
remains a no-op (ADR-P6) and does not advance the generation.
Reuse additionally requires matching paint key and zero damage;
a generation change is reported for diagnostics and accompanies
the existing full-redraw invalidation paths (resize clears
retained state in Frame). Explicit-GPU errors propagate;
Auto transitions to CPU once and re-executes in full
(ADR-P5), never reporting the failed attempt as partial.

### ADR-R6: CustomPaint

Custom paint is never fingerprinted: scenes containing it
always execute in full, with `fallback_reason = "custom-paint"`
when reuse/partial was otherwise requested. `PaintSink::
local_bounds` (ADR-T7) remains the authoritative damage
geometry for custom nodes. No callback is invoked merely to
compute a cache key.

### ADR-R7: Known limitations (to M06.4+)

- GPU partial still records every command; only rasterization
  is scissor-bounded. Command-filtered GPU recording and the
  GPU allocator/budget rewrite belong to M06.4.
- Layer interiors are never bounds-skipped on CPU (group
  filters can pull pixels from outside the damage rect).
- Transformed elevation shadows render as expanded paths
  without blur (M06.2 approximation); their damage expansion
  covers the expanded geometry.
- Backdrop blur scenes always execute in full.

## GPU resources and vector rasterization (Phase M06.4)

### ADR-R8: Frame resource ownership and synchronization

Offscreen rendering uses one command pool/buffer/fence set
(one frame in flight): every submission waits on the previous
fence before the buffer is reset (`wait_previous`), so no
staging memory, descriptor set or buffer is reused while GPU
work may still reference it. Native presentation rotates two
frame slots with their own fences/semaphores (ADR-P4), but
all slots render into the single persistent target, whose
accesses are strictly ordered by those fences; swapchain
images are owned by the swapchain, never by frame slots.
Device-wide idle remains confined to teardown, surface
recreation and recovery paths — ordinary frames wait only on
the specific fence that guards reuse. Deferred destruction
(texture/mask/atlas/pool retirements) is fence-completed via
the frame+3 retirement discipline: entries become reusable or
destroyable only after `sweep` observes the retirement frame
elapsed under that discipline, and pool eviction only ever
destroys `Free` entries. `submissions` counts successful
`vkQueueSubmit` calls at the single choke point.

### ADR-R9: Memory budgets and layer exhaustion

Per-subsystem caps (textures, masks, pool, atlas pages) come
from `MemoryBudget` and are reported in aggregate
(`budget_aggregate_bytes`, `budget_exceeded`); requested
allocation bytes are accounting estimates, not driver-reported
residency. Pool acquisition failure during layer planning is
no longer swallowed: the planner records it, preparation
propagates `GpuError::Unsupported`, Auto falls back to CPU for
the frame (documented REN-03 contract), and explicit GPU
surfaces the error. `layer_alloc_failures` counts these
events. Degenerate layers (oversize or beyond depth 8) keep
their existing counted, CPU-parity drop behavior and are
rejected by the pre-execution compatibility check. Backdrop
and shadow temporaries follow the same propagation rule.

### ADR-R10: Vector aggregate limits (tiling evaluated, deferred)

Per-job GPU coverage limits (262,144 edges; 16.7M pixels) are
now complemented by per-frame aggregate caps (64 MiB packed
edges and 64 MiB packed output, checked arithmetic). Jobs
beyond the aggregate route to the hybrid CPU scanline with a
counted `aggregate-limit` fallback — never clipped, dropped,
or allowed to overflow a storage buffer. Tiled coverage was
evaluated and deferred: the current dispatch evaluates each
job's edges per pixel, and measurements on RADV (300-shape
scene: warm GPU total ≈5.0ms vs CPU ≈15.8ms; cold GPU ≈111ms
dominated by pipeline creation) show the hybrid scanline —
already row-bucketed on CPU — is the cheaper correct route for
the heavy jobs Auto rejects. A tiled design would need a new
compute shader with per-tile edge binning plus winding
prefixes from external edges (non-trivial for NonZero/EvenOdd
correctness at tile borders); it remains future work, not a
silent half-measure. `coverage_ssbo_bytes` reports current
edge+output SSBO capacity.

### ADR-R11: Snapshots

CPU backdrop blur copies only the backdrop region (plus
filter margin) from the parent surface — full-frame clones
were removed (`backdrop_snapshot_bytes` counts them per
frame). GPU native presentation copies the persistent target
into the acquired swapchain image in full: swapchain images
rotate, so a region copy would present stale or undefined
content outside the region; region-only copies are therefore
incorrect for that step and remain full by design (the raster
work itself is scissor/filter-bounded). Text segment
snapshot copies are already counted (`text_segment_*`).

## ADR-P7: Application lifecycle (M06.4.1)

- One `ImeActivity` per application with
  `android:launchMode="singleTask"`: repeated launches bring
  the existing instance/task forward instead of stacking
  duplicate activities, runtimes or surfaces. Internal
  navigation is the app's `Navigator`; the activity itself is
  never re-launched per screen.
- System Back enters Rust exactly once via the activity's
  legacy `onBackPressed` (the framework
  `OnBackPressedCallback` classes are not in the public SDK
  stub jars — verified against API 34/35 `android.jar` — so
  the modern callback API is not used). Dispatch order is
  unchanged: IME, back bindings (overlays/navigator), app
  `on_back`, focus clear; unconsumed Back finishes the
  activity through the default dispatcher behavior.
- No immersive/fullscreen forcing: the decor fits system
  windows, status/navigation bars stay system-managed, and
  `SafeArea` consumes the content-rect insets the host
  reports. Cutout/display geometry arrives through the same
  content-rect/configuration-change path as resize.
- Deployment reuses the installed APK when its compiled
  content (dex + native library) is unchanged; otherwise it
  updates with `adb install -r` (data and signing identity
  preserved, never an uninstall). Hot-reload patches never
  reinstall.

## Measured presentation behavior (M06.1)

the authorized physical POCO device (Adreno 619), Gallery, Auto→GPU:
`gpu attach: attached=true`, `mode=native`, 5 swapchain images,
0 errors; Engine Diagnostics reports acquire ≈0.10 ms CPU and
present call ≈0.61 ms CPU (API durations, not display latency).
Desktop validation (RADV + Khronos validation layer,
`KAIRUX_VULKAN_VALIDATE=1`): GPU test suite passes with no
validation messages. Validation layers were not exercised on
the Android device, so zero validation errors on device are
**not** claimed.
