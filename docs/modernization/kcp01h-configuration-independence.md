# KCP.01H — Configuration Independence & Template Migration

Status: framework-level acceptance achieved; template
migration **proposed and validated in temporary copies
only** — secondary repositories are untouched pending
owner authorization. Physical Linux verified; physical
Android **BLOCKED** (no device attached in this
environment). Baseline: `142d1bf` (KCP.01D) + the
config-independence test commit. Tags: CONFIRMED,
VERIFIED ON PHYSICAL HARDWARE, VERIFIED BY AUTOMATED
TEST, PROPOSED, VALIDATED IN TEMPORARY COPY, BLOCKED,
DEFERRED, REQUIRES OWNER AUTHORIZATION.

## 1. KCP.01G status (verified, not assumed)

No KCP.01G commits exist in this repository: HEAD before
this milestone was `142d1bf` (end of KCP.01D), and the
Android host still initializes through the pre-01G
correction path (`resize_physical_with_density` from the
content rect — exact physical metrics, but the first
build runs at configured dimensions and is corrected,
exactly the eager pattern KCP.01A removed on Linux).
This does **not** block configuration independence:
Android never required `desktop/window.rc` (density
comes from the activity, size from the content rect).
Host-first Android migration remains KCP.01G scope.
**Superseded by KCP.01G** (`kcp01g-android-native-surface.md`):
host-first initialization implemented and verified on
physical hardware; the correction path described here
no longer exists.

## 2. Consumer inventory (verified by grep, all repos)

Framework (`kairux`): `AppConfig` parser keys
`width`/`height`/`scale` (optional; defaults 640x420,
scale 1 implicit), `dimensions()`/`with_dimensions()`,
`scale()`/`scale_explicit()` (KCP.01D), `App::size()`/
`App::scale()`, `render_app`/`--ppm` dimensions
(offscreen-explicit by definition), Gallery's own
`640x900` preference (optional). **No framework code
requires a `window.rc` file to exist.**

Generated projects (CLI + web mirrors): template
`app.rs` concatenated `include_str!("../../desktop/window.rc")`
when a desktop platform was enabled, and the generators
emitted that file with `640x420 scale 1` — a mandatory
file dependency by construction, supplying only
preference values the native hosts no longer need.

Examples (`kairux-ejemplos`, 9 apps): every
`desktop/window.rc` is now classifiable as an *optional
initial-size preference* — each `config()` already puts
title/theme/font inline and concatenates the file only
for width/height/scale. None of the nine depends on the
file for correctness (see §6, NIVORA temp validation).
`widget-gallery` never used one.

## 3. Responsibility model (now enforced by construction)

- **Preferences** (optional): title, theme, font,
  backend, initial size request, explicit density
  override.
- **Native authority**: drawable surface size and
  effective density from the host (X11 geometry +
  KCP.01D discovery on Linux; activity + content rect
  on Android). Never sourced from configuration.
- **Offscreen explicit**: `Runtime::new`, `render_app`,
  PPM and fixtures keep exact configured dimensions by
  definition; no monitor discovery is involved.
- **Compatibility**: existing `window.rc` files and
  parser fields keep working identically (§5).

## 4. Minimum configuration-independent application

No new API was required — the model already existed
after KCP.01A–D. The smallest conventional application
is the existing template shape with preference-only
configuration:

```rust
impl Application for App {
    fn config(&self) -> std::io::Result<AppConfig> {
        "title = Demoapp\ntheme = light\nfont = roboto\n".parse()
    }
    // build(...) unchanged
}
```

Equivalently `App::new(app).title("Demoapp").run()` with
no size/scale overrides at all. **Framework code changes
in this milestone: regression tests only** (parser
minimal/legacy/explicit cases, minimal-config offscreen
render, implicit-default native startup). No API was
removed or added; `window.rc` support is preserved.

## 5. Compatibility evidence

- Legacy string `width = 1360 / height = 840 / scale = 2`
  still parses as explicit preferences (tested).
- Explicit scale remains pinned end-to-end (native
  harness at `scale = 2`: one build at logical 477x536
  over a 954x1072 tile — identical outcome to KCP.01C).
- Legacy full configuration (size+scale keys, as old
  generated projects have) starts with exactly one build
  at the actual surface on Linux (harness, this session):
  treated purely as a request, overridden by the WM.

## 6. Physical validation (Linux, this machine)

Arch + niri/XWayland, Radeon 610M, two real outputs.

- **Generated app (temp CLI template, local framework):**
  no `desktop/` directory generated; runs at tile
  954x1072 with correct centered layout (screenshot).
- **Gallery:** startup without mandatory configuration
  (its 640x900 preference is overridden by the tile),
  density provenance + monitor shown, resize/reflow and
  monitor move verified (KCP.01D evidence stands).
- **NIVORA temp copy** (`desktop/` deleted, include
  removed, dep patched to local framework): renders
  correctly at 954x1072 (screenshot). Original in
  `kairux-ejemplos` untouched.
- **Vulkan (strict `backend = gpu`, Radeon 610M):**
  presents correctly; first build 440ms including GPU
  initialization (one-time), vs ~9ms CPU-backend —
  startup cost is device creation, not configuration.
- Startup build counts: rc-less, legacy-explicit, and
  discovery paths all build **exactly once** at the
  actual surface (host-first since KCP.01A). Removing
  the file changes no runtime counts — the win is
  developer-experience simplification, not performance.

## 7. Android status

**BLOCKED for physical acceptance:** `adb devices` shows
no attached device in this environment, so no physical
run, screenshot, orientation/keyboard, or Adreno Vulkan
evidence exists for this milestone. Compile validation
only: the rc-less generated project passes
`cargo check --target aarch64-linux-android` (NDK 28.2),
and the standalone host crate still compiles against the
current framework. No device settings were touched (no
device was present to touch). The §23 physical scenarios
remain pending a device; the code path itself is
unchanged and was never file-dependent.

## 8. Template migration specifications (PROPOSED)

Validated in isolated temporary copies (`/tmp`, not
committed anywhere); real repositories untouched.

**CLI (`kairux-cli`)** — modify:
`templates/app.rs` (preference-only `config()`),
`src/main.rs` (drop `window_config` branch, the
`desktop/window.rc` file emission, and the now-unused
`desktop_enabled`), `tests/cli.rs` (assert absence of
the file/keys), `README.md` (one paragraph). Validation:
temp-copy suite green (18/18 integration tests; two
pre-existing probe flakes in `src/probe.rs` unrelated —
they pass isolated, race on shared PID temp dirs, and
the file is untouched by this migration). Generated
project runs natively (above).

**Web (`kairux-web`)** — modify `src/lib/project.js`
(`buildAppRs` always preference-only; stop emitting
`desktop/window.rc`; drop now-unused `hasDesktop`),
`tests/project.test.mjs` (sizes/assertions),
`tests/campaign.test.js` (parity fixture), README parity
note. Validation: temp-copy suite 29/29 including
**generator parity against the migrated CLI binary**
(`KAIRUX_CLI_BIN`) — web and CLI scaffolds remain
byte-equivalent. Owner's 19 uncommitted web files were
preserved (copy made read-only from the working tree).

**Examples** — per app: delete `desktop/window.rc`,
replace the `include_str!` concat argument with nothing
(NIVORA validated exactly this way). No example needs
its file for correctness; `dashboard` (1280x800) loses
its larger *requested* initial size and will open at the
default request instead — still a preference change only.

**Distribution sequence (required, not executed):**
(1) this framework state accepted; (2) owner authorizes
publishing a framework revision and the metadata commit
repinning `release.toml` (currently `c9de31d` — templates
must not ship against it: density discovery and
explicit-scale semantics are newer); (3) CLI pin bump +
template migration; (4) web pin bump + generator
migration; (5) matching docs. Until (2), generated
projects must keep targeting the declared pin.

## 9. Deferred platforms

Windows (01E) and macOS (01F) are untouched by the
migration design: both adapters already accept
preference-only configuration (their density remains
the configured scale until those milestones). The
confirmed macOS pointer double-conversion (KCP.01D §6)
is recorded for 01F and unchanged here.

## 10. Validation summary

Framework: workspace tests green (see commit), clippy
`-D warnings` (host default + vulkan, windows-gnu,
apple-darwin), rustfmt, rustdoc, `cargo +1.88 check`
(host + windows + both Apple arches), Android host
crate check. CLI temp: 18/18 integration. Web temp:
29/29. Generated app: Linux run + Android compile
check. Physical pointer/touch interaction: **NOT
VERIFIED** (no injection/touch in this environment).
