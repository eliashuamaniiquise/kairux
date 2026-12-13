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

## Measured presentation behavior (M06.1)

POCO `e552b01b422a` (Adreno 619), Gallery, Auto→GPU:
`gpu attach: attached=true`, `mode=native`, 5 swapchain images,
0 errors; Engine Diagnostics reports acquire ≈0.10 ms CPU and
present call ≈0.61 ms CPU (API durations, not display latency).
Desktop validation (RADV + Khronos validation layer,
`KAIRUX_VULKAN_VALIDATE=1`): GPU test suite passes with no
validation messages. Validation layers were not exercised on
the Android device, so zero validation errors on device are
**not** claimed.
