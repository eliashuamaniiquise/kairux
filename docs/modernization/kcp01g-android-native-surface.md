# KCP.01G — Android Native Surface, Responsive Architecture & Physical Hardware Acceptance

Status: implemented and physically validated on the
owner's device (2026-12-17). Baseline: `10c40ab`
(KCP.01H). Tags: VERIFIED, FIXED, PARTIAL, NOT VERIFIED,
DEFERRED.

## 1. Hardware (verified by ADB, read-only)

Xiaomi 2201116PG (`veux`), Android 13 / API 33,
arm64-v8a, Snapdragon 695 (SM6375 / holi), Adreno 619
(Vulkan + GLES 3.2 V@0530.0), physical panel
1080x2400 @ 440dpi (density 2.75), 7.3 GiB RAM listed.
No `debug.kairux.backend` override was set (Auto
resolves to Vulkan). The device rebooted mid-session
(owner-initiated after a hang) and was unlocked by the
owner before the validation runs below.

## 2. Previous Android architecture (baseline, measured)

`install()` created the Runtime immediately at
configuration dimensions (GalleryApp's 640x900
preference), ran a first build+render at that size,
registered fonts/services, and only then did
`cb_window_created`/`cb_on_content_rect_changed` resize
the frame and rebuild — repeatedly. Measured cold start
(logcat, release host APK): `host installed` → GPU
attach → **three** `resize_to_window: rebuilding`
cycles at 1080x2400 (window_created, window_resized,
content-rect), i.e. 1 provisional + 3 correction builds
and matching framebuffer/target recreations.
`am start -W` cold: 975ms (first launch).

## 3. Corrected architecture

Construction is deferred to the first valid native
surface (host-first, KCP.01A pattern):

```text
ANativeActivity_onCreate -> install (deferred, no build)
  cb_window_created/resized: acquire + density, defer
  cb_on_content_rect_changed / config change / redraw:
    try_construct_runtime (exactly once)
      SurfaceMetrics(content physical size, activity
      density), insets installed pre-build (new
      constructor parameter), backend probe at the real
      size, fonts + wake callback + clipboard once
    -> first (and only) startup build at real metrics
    -> GPU attach at exact size -> first present
  later changes: resize_surface / _for_keyboard
    (dedup on the full metrics triple; insets set
    before the single rebuild; IME height changes use
    the keyboard-aware variant with editor reveal)
```

All callbacks guard the deferred state: pre-surface
input is consumed and dropped, lifecycle calls no-op
safely, and destruction terminates only a constructed
Runtime. Activity recreation does not occur for
rotation on this host (`configChanges` includes
orientation/screenSize/density), so the Runtime and its
state survive rotation in-process; process death is
not persisted (except the pre-existing debug-only
reload-state file).

## 4. Mathematical contract on device

Content area 1080x2310 physical @ 2.75 (status-bar top
inset 90px physical = 33 logical):

- Logical viewport: **393x840** available
  (`round(1080/2.75)=393`, `round(2310/2.75)=840`).
- Diagnostics show exact logical 392.7x840.0 and
  axes **W Compact · H Expanded · Portrait (0.45)**.
- Density provenance: `NativeScale` (activity density).
- Insets are not double-subtracted: window logical
  height 873 minus top inset 33 = available 840, and
  every resize installs insets before its single build.

## 5. Responsive and layout evidence (physical)

- Portrait: AdaptiveGrid 2 columns; distribution
  switches to column at Compact width.
- Landscape (2400x1080): grid reflows to **4 columns**;
  rotation produced exactly the expected resize
  sequence (window resize → content-rect correction,
  one rebuild each, state intact).
- Rotation back to portrait restored layouts; scroll
  position survived rotation (same screen/offset).
- NIVORA (temp copy, local framework, no `window.rc`):
  portrait hero/cards/stats correct with no overflow;
  landscape wide layout correct (hero split, bounded
  planet, stats column). One app-level observation:
  NIVORA's header does not consume the top inset, so
  its logo sits under the system clock — application
  design (it receives the same inset via
  `ctx.viewport()`), not a host defect. No framework
  patch was made for it.

## 6. Input, keyboard, lifecycle (physical)

- Taps navigate correctly in both orientations
  (Gallery sections, NIVORA tabs and speed toggle hit
  under density 2.75 — coordinate conversion coherent).
- Scroll: finger-up/content-down and finger-down/
  content-up both work in portrait. In landscape,
  repeated ADB downward drags did **not** scroll back
  up (content-up swipes worked); not reproduced as a
  framework defect — ADB synthetic gestures in
  landscape coordinates are the suspect variable, and
  no physical finger drag was performed for this case.
  Classified **PARTIAL**.
- Keyboard: TextField focus → IME opens, content rect
  shrinks (2400→1804), one keyboard-aware rebuild;
  typing commits visibly; Back closes IME, content
  restores with one rebuild; field text preserved.
- Home/background → relaunch resumes the same process
  and state (15-minute stability session below).

## 7. Rendering backends (physical)

- **Vulkan (Auto→Adreno 619 and GPU diagnostics):**
  presents natively; diagnostics frame totals on the
  Gallery screen: layout 0.187ms, composition 0.117ms,
  rasterization 4.134ms, total 5.489ms (last frame).
  Perf Lab animation (1000 elements): median 29.3ms,
  p95 82.1ms, p99 132.5ms — a deliberately heavy
  scenario above the 60Hz budget; recorded as-is for
  later performance work (KCP.03), not a 01G defect.
  Rotation spike frame: 501.9ms last-frame total.
  `dumpsys gfxinfo` framestats reports 0 frames on
  this build (Vulkan swapchain bypasses legacy stats);
  in-app diagnostics are the source used here.
- **CPU (transient `debug.kairux.backend=cpu`, cleared
  after):** renders correctly via the ANativeWindow
  mirror (`Renderer: own software renderer (CPU)`),
  cold start 276ms in that single sample.
- GPU errors: none observed (`errors=0` in diagnostics
  and resize logs throughout).

## 8. Stability session (15 minutes, physical)

Scripted ADB navigation/scroll/Home-resume cycles for
~15 minutes on the Gallery: the process (single PID)
never died or restarted, battery temperature stayed
31.6–32.9 °C, no FATAL/ANR/`kairux` errors in logcat,
ending memory: TOTAL PSS 65,324 KB / RSS 154,220 KB
(native heap ~35 MB; first sample PSS was 91,002 KB —
shared-page accounting varies; no growth trend across
the session). No state loss across background cycles.

## 9. Validation

- New Runtime test: keyboard-aware resize rebuild
  sequencing + dedup (`native_surface` suite, 29 tests).
- Host crate compiles for `aarch64-linux-android`
  (all targets). Its desktop-target check was already
  broken before this milestone (`c_void` cfg in
  `input.rs`, untouched here) — noted, not fixed.
- Workspace: 1374 passed / 0 failed / 24 ignored;
  clippy `-D warnings` clean (host default + vulkan,
  windows-gnu, apple-darwin x86_64); rustfmt, rustdoc;
  `cargo +1.88 check` clean (host, windows-gnu, both
  Apple arches); Android host crate check clean.
- Physical: Gallery (portrait/landscape, Responsive
  Lab, Forms+IME, Perf Lab, Diagnostics), NIVORA temp
  copy (portrait/landscape), CPU + Vulkan backends,
  15-minute stability session. Screenshots were taken
  with `adb exec-out screencap` and inspected.

## 10. Remaining limitations

- Landscape drag-down (content-up) via ADB synthetic
  gestures not reproduced; physical finger drag not
  performed for that case (**PARTIAL**).
- No multi-window/split-screen validation (device has
  the capability; not exercised).
- Rotation still costs two rebuilds (window resize,
  then content-rect correction) — inherent to the
  NativeActivity callback order; startup is one build.
- Process-death persistence remains debug-only reload
  state (pre-existing contract, unchanged).

## 11. Follow-up analysis: scroll/navigation discordance

Owner-reported perceived discordance in navigation and
scrolling was investigated at the Runtime level with
deterministic probes (both drag directions, single-move
drags, wheel signs, start-point dependence):

- **CONFIRMED + FIXED — claim-move delta loss**
  (`lib/src/runtime/pointer.rs`, arena `ScrollFirst`):
  the displacement accumulated up to and including the
  claiming move was discarded. Multi-step drags lagged
  the finger by one step (120px travel applied 80px);
  a single-move drag applied **zero**. This is the main
  "scroll feels dead/sticky" defect and also amplified
  short-drag failures everywhere. `ScrollFirst` now
  applies the accumulated displacement at claim
  (finger-follow). The GST-04 chaining test expectation
  was updated from the lossy 270px to the conserved
  350px total travel. Both drag directions and wheel
  signs are symmetric at Runtime level after the fix
  (new regressions in `tests/scroll_engine.rs`).
- **By design — start-point pinning:** the scroll
  target is resolved at the touch-down point
  (`scroll_areas_at_full(start)`); drags starting on a
  header/appbar never scroll even after entering the
  scroll area (verified: start above the area applies
  nothing; at/inside the area edge it engages). This
  matches toolkit convention (standard hit-test-at-down)
  and explains most landscape ADB drag-down failures:
  in landscape the appbar+inset zone is ~25% of the
  393px logical height, so early downward swipes landed
  on it. Not changed; recorded so the behavior is a
  conscious contract, not a surprise.
- **Dead keys:** `PageUp`/`PageDown` have no consumer
  anywhere in the framework (editors use Home/End for
  carets): page keys do not scroll viewports today.
  Recorded as a navigation gap for a later milestone
  (needs a target-selection design: focused scroller).
- **Windows wheel was entirely unhandled** (no
  `WM_MOUSEWHEEL`): implemented with the Linux sign
  convention and sub-notch accumulation (cross-compiled
  + decoder unit tests; native execution pending).
  macOS wheel remains unimplemented (KCP.01F scope).
