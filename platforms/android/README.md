# Android — building, packaging and the graphics host

This folder contains two pieces:

- **`host/`**: Kairux's Android graphics host (cdylib
  `kairux_android_host`), already functional: `NativeActivity`
  (via the Java activity `org.kairux.host.ImeActivity`, which adds
  the IME bridge) with real callbacks, an `ANativeWindow`, primary
  touch input, lifecycle and frames via `Choreographer`. By
  default it packages the Widget Gallery; `project` mode packages a
  project's `app.rs` (see "Building and packaging" and "The
  graphics host" below).
- **`probe/`**: the historical diagnostic library
  (`kairux_android_probe`), which creates no window and presents no
  pixels; it only exercises cross-compilation and the minimal
  `NativeActivity` contract. Kept as a reference for the packaging
  pipeline.

Validation is always on the **physical phone** (never emulators;
see the policy in `AGENTS.md`): compiling and signing the APK does
not claim support until it renders and interacts on the real
device.

## Requirements (verified on the development machine)

| Tool | Verified state |
|---|---|
| Rust (`aarch64-linux-android` installed) | ✅ `rustup target list --installed` |
| Android SDK | ✅ `~/Android/Sdk` (build-tools 36.0.0, platforms 35/36) |
| Android NDK | ✅ `28.2.13676358` (clang API 33, llvm-readelf/nm/strip) |
| `adb` | ✅ 1.0.41 (system) |
| `zip` | ✅ on PATH |
| JDK (`java`/`javac`/`keytool`) | ✅ Android Studio JBR 25.0.4 (Toolbox), detected by `build.sh` with nothing to install |

The JBR is resolved per process (`JAVA_HOME`/PATH only inside the
script): `~/.local/share/JetBrains/Toolbox/apps/android-studio/jbr`.

Test device: **2201116PG** (Android 13, API 33, ARM64-v8a,
1080×2400, 440 dpi = 2.75×), authorized over USB (select your own unit with `adb devices -l`).

## Path resolution (not tied to one machine)

Order applied by `build.sh`/`install.sh`:

1. Variables: `ANDROID_HOME`, then `ANDROID_SDK_ROOT`; NDK:
   `ANDROID_NDK_HOME`, then the latest `ndk/*` in the SDK.
2. The development machine defaults documented above (detecting is
   not assuming: every path/tool is checked to exist and failures
   come with a clear message).
3. Versions by variable: `KAIRUX_ANDROID_BUILD_TOOLS`,
   `KAIRUX_ANDROID_API` (linker, default 33),
   `KAIRUX_ANDROID_MIN_SDK` / `KAIRUX_ANDROID_TARGET_SDK`
   (default 33), `KAIRUX_ANDROID_COMPILE_SDK` (`android.jar`,
   default 35).

Deliberately distinct levels: linker API (clang per level),
manifest `minSdk/targetSdk` (33 = the device's API) and resource
platform (35, the installed one used to compile resources). If the
target device changes, adjust them via environment without
touching the scripts.

## Building and packaging

```bash
rustup target add aarch64-linux-android   # only if missing; never auto-installed
platforms/android/build.sh
```

The script (without touching global Cargo configuration):

1. Exports **only in its own process**
   `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=<NDK>/…/aarch64-linux-android33-clang`.
2. Builds the diagnostic (`probe/`, Rust cdylib depending on the
   `kairux` crate by path) with `cargo build --release --target aarch64-linux-android`.
3. Validates the ELF: `Machine: AArch64`, defined symbol
   `ANativeActivity_onCreate`, and the `NEEDED` list (only
   `libdl/libm/libc`), via the NDK's `llvm-readelf`/`llvm-nm`.
4. `aapt2 link` with `AndroidManifest.xml` + the compile platform's
   `android.jar`, adds `lib/arm64-v8a/*.so` uncompressed
   (`zip -0`) and applies `zipalign -P 16 -f -v 4`, verifying with
   `-P 16 -c -v 4` (16 KiB page alignment for the `.so`; distinct
   from the ELF `LOAD` segment alignment, which already comes out
   at `0x4000`).
5. Signs **only if** there is a JDK, `apksigner` and a key (below).
   Artifacts in `target/android/`: `kairux-android-probe-unsigned.apk`,
   `kairux-android-probe-aligned.apk` and, if signing,
   `kairux-android-probe.apk`.

Exit codes: `0` signed and verified; `3` aligned APK ready but
signing impossible (no JDK, or no usable password for an existing
key); `1` build/packaging error. On the current machine it signs
with Android Studio's JBR and the local development key.

CLI modes:

- `kairux run android` (**development / hot reload**): `build.sh run`
  builds in **debug** profile (incremental, `cargo build` without
  `--release`, into `target/android/cargo-project-debug`), links
  with `aapt2 --debug-mode` (a *debuggable* APK, `app-debug.apk`),
  signs, installs with `adb install -r` and opens the app; the CLI
  then watches the sources and, when a reloadable change is saved
  in `app.rs`, patches it in the running process without
  recompiling or reinstalling (Ctrl+C to exit; `--once` = a single
  pass with no watching).
- `kairux build android` (**release**): `build.sh project` builds
  with `cargo build --release`, links without `--debug-mode` and
  leaves the signed package at `target/android/app.apk` without
  installing it.

### Development signing

- Key **outside the repo** by default:
  `~/.config/kairux/android-dev.keystore` (alias `kairux-dev`),
  overridable with `KAIRUX_ANDROID_KEYSTORE` /
  `KAIRUX_ANDROID_KEY_ALIAS`.
- The password resolves frictionlessly, in this order:
  1. `KAIRUX_ANDROID_KEYSTORE_PASSWORD` in the environment, if set.
  2. The development file
     `~/.config/kairux/android-dev.password` (overridable with
     `KAIRUX_ANDROID_KEYSTORE_PASSWORD_FILE`), loaded into the
     environment **only inside** `build.sh`'s process.
  3. If there is no key and no password, `build.sh` **generates
     both automatically**: a random password stored only in that
     file (0600 permissions) and an RSA 2048/10000-day key
     (`CN=Kairux Dev`) via `keytool`. The password is never printed
     or written to the repository (`*.keystore`/`*.jks` are in
     `.gitignore` in case someone generates one inside).
- If the key exists but there is no usable password (neither
  environment nor file), signing blocks with `exit 3` and an
  actionable message (set the variable, restore the file, or
  delete the key so a new one is generated). Without a JDK nothing
  can be generated or signed: `apksigner` exists in build-tools
  but is a Java launcher (`java: not found`).
- Verification: `apksigner verify --verbose --print-certs` +
  `zipalign -P 16 -c -v 4` (both in the pipeline when signing).

This is a development key for physical testing, **not** a
publishing key.

### 16 KiB pages (two distinct alignments)

- **ZIP**: `zipalign -p` page-aligns the APK's `.so` entries
  (with `extractNativeLibs=false` the system maps the library
  from the APK; alignment is verified with `zipalign -c -p 4`).
- **ELF**: the generated library's `LOAD` segments already come
  out with `p_align 0x4000` (16 KiB) with the current NDK
  28/rustc (verified with `llvm-readelf -lW`), making it
  compatible with 16 KiB page devices. If a toolchain change
  lowered that alignment, `-C link-arg=-Wl,-z,max-page-size=16384`
  would have to be pinned for the target.

## The graphics host (Phase 7.6.3)

`host/` is a second reusable cdylib (a generic `install` over an
`Application`) with the graphics demo: NativeActivity callbacks
(resume/pause/destroy/focus/window/input/configuration/low-memory),
`ANativeWindow` with RGBA8888 presentation (RGB24→RGBA conversion
respecting stride), primary touch input via
`AInputQueue`+`ALooper`, and frames via `Choreographer` on the
activity's main thread. The activity the manifest declares is not
plain `NativeActivity` but `org.kairux.host.ImeActivity` (Java, in
`host/java/org/kairux/host/`): it extends `NativeActivity` and adds
the IME `View`/`InputConnection`, whose `classes.dex` is generated
by `build.sh` itself with `javac`+`d8` in every mode except
`probe`. By default the host instantiates the Widget Gallery
(`kairux::gallery::GalleryApp`, the same one running on desktop);
the host's `build.rs` selects the application and, for a project,
the pipeline points `KAIRUX_ANDROID_APP_RS` at the app's `app.rs`.
It is packaged with the same pipeline in host mode:

```bash
platforms/android/build.sh host   # target/android/kairux-android-host.apk (signed, if there's a JDK)
platforms/android/install.sh target/android/kairux-android-host.apk <device-serial>
```

`platforms/android/build.sh counter` reuses the host and packages
the counter's `app.rs` from the sibling `kairux-ejemplos` repo
(`../kairux-ejemplos/proyecto-ejemplo/lib/src/app.rs`) as
`org.kairux.counter` into `target/android/kairux-android-counter.apk`.

From a new app's root, use `build.sh project`. `project` mode also
accepts an explicit path. It takes `lib/src/app.rs`, links the
`android/AndroidManifest.xml` manifest with the `android/res`
resources and writes `target/android/app.apk` at that root. The
Android entry point is built with the host crate and Kairux's
internal dependency. The app's `Cargo.toml` may keep pointing at
the desktop executable.

From that root, `kairux run android` selects an authorized
physical phone, builds in debug, installs and opens the APK
package, and watches the sources without reinstalling (hot reload
in the running process: saving a reloadable change in `app.rs` —
the `Scaffold` body, `live_region`/`live_view!` regions, `.kui`
files or a `theme.text("…")` literal— patches it live while
keeping app state; other changes require restarting the command).
With several phones, pass `--serial SERIAL` or define
`ANDROID_SERIAL`; `--once` runs a single pass with no watching.
`kairux build android` leaves the signed release at
`target/android/app.apk` without touching the phone. The Android
SDK may ask for confirmation on the phone when installing a new
package.

The CLI distinguishes platforms in `build`/`run <platform>`
(`android`, `linux`, `ios`, `windows`, `macos`/`mac`): desktop
platforms build and run the native binary of the current host (no
cross-compilation yet; on another host the error is explicit), and
`ios` is recognized but its host is pending.

Verified state on this machine: builds for ARM64, signed APK
(v3 scheme) installed on the physical phone, with rendering,
interaction, animation and suspend/resume checked.

Stabilization (Phase 7.7):

- **Safe areas**: `onContentRectChanged` (`ARect`) clipped to the
  window; the `Frame` is sized to the content rect and presented
  offset to its physical origin (the rest filled with the
  background). With no notified rect the whole window is used.
  Touches outside the content produce no events.
- **Vertical touch scroll**: `Idle/PRESSED/Dragging` state machine
  with a 14 logical-pixel threshold; crossing it cancels the
  press (never a click) and emits `Scroll` events anchored to the
  gesture origin, keeping the subpixel remainder.
- **Frames**: the host requests a `Choreographer` callback while
  `Runtime::frame_wait` reports pending work. The engine keeps
  offsets, interpolation and rendering. When the keyboard shrinks
  a focused editor's area, the engine animates its scroll and
  restores the previous offsets when the full area returns.
- **Performance (opt-in)**: `adb shell setprop debug.kairux.perf 1`
  before launch enables presentation/render/tick counters (means
  and percentiles, log summary every 60 presentations). Restore
  with `setprop debug.kairux.perf 0`. Off by default and cost-free
  per frame.
- **Rotation**: the manifest declares
  `configChanges="orientation|screenSize|density|keyboardHidden"`
  to absorb changes without recreating the activity; its physical
  validation requires rotating the phone (pending, see below).

## Physical installation

```bash
platforms/android/install.sh                # detects the only authorized physical device
platforms/android/install.sh <apk> <serial> # explicit
```

It rejects emulators (`emulator-*` serial or `ro.kernel.qemu=1`),
requires exactly one physical device when no serial is passed,
and only ever runs `adb install -r` (preserves data; if the
signature differs from a previous version, ADB fails and the
uninstall decision belongs to the developer — the script never
uninstalls). Without a signed APK the script refuses before
touching the device; with the unsigned aligned APK, ADB rejects
it with `INSTALL_PARSE_FAILED_NO_CERTIFICATES` (the latter
verified).

Manual probe launch (if its APK is signed):
`adb -s <serial> shell am start -n org.kairux.probe/android.app.NativeActivity`.
An app's host launches with its own package:
`adb -s <serial> shell am start -W -n <package>/org.kairux.host.ImeActivity`
(or, in development, directly with `kairux run android`).

## NativeActivity contract (checked against NDK 28 headers)

Source: `…/ndk/28.2.13676358/…/sysroot/usr/include/android/native_activity.h`.

- Entry: `void ANativeActivity_onCreate(ANativeActivity*, void* savedState, size_t)`,
  located by the system as an exported symbol of the
  `android.app.lib_name` library. `savedState` must be copied
  before returning if it is to be kept.
- `ANativeActivity.callbacks` is assigned by the framework: the
  pointer is **not** replaced; the future host will write the
  fields of its table (onStart/onResume/onPause/onStop/onDestroy,
  onNativeWindowCreated/Destroyed, onInputQueueCreated/Destroyed,
  onConfigurationChanged, onLowMemory, onContentRectChanged…).
- Threads: callbacks arrive on the activity's main thread; the
  future input loop will serve `AInputQueue` from that thread
  (`ALooper` pattern from `android/looper.h`).
- The diagnostic (`probe/`) installs no callbacks, holds no
  global state and creates/destroys its `Frame` inside each
  `onCreate` wrapped in `catch_unwind` (no Rust unwinding across
  the FFI boundary). Parameters are declared opaque
  (`*mut c_void`) without copying struct definitions. The real
  host (`host/`) does install its table callbacks and retains its
  `HostState` for the activity's lifetime, with the same
  `catch_unwind` protection at the FFI boundary.

## Testing on the physical phone

```bash
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$HOME/Android/Sdk/ndk/28.2.13676358/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android33-clang"
cargo test --target aarch64-linux-android --no-run
rustc --edition=2024 --target aarch64-linux-android \
    -C linker="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER" \
    --test tests/typography/main.rs -o target/typography_tests_android

SERIAL=<your-device-serial>  # from `adb devices -l`
adb -s "$SERIAL" shell mkdir -p /data/local/tmp/kairux-tests
# push each generated executable and run it directly, e.g.:
adb -s "$SERIAL" push <executable> /data/local/tmp/kairux-tests/<name>
adb -s "$SERIAL" shell /data/local/tmp/kairux-tests/<name>
adb -s "$SERIAL" shell rm -rf /data/local/tmp/kairux-tests   # only what was created here
```

These are self-contained in-memory tests (same engine, no window):
their success does not claim Android graphics support.

## Troubleshooting

- **`no JDK` / blocked signing (exit 3)**: install a JDK 17+
  manually and verify `java -version`/`keytool`. The development
  password no longer needs exporting by hand in normal use:
  `build.sh` loads it from `~/.config/kairux/android-dev.password`
  and, with no key, generates key+password automatically. You
  only need `KAIRUX_ANDROID_KEYSTORE_PASSWORD` to use another key
  (or to recover an existing key whose password file was lost).
- **`INSTALL_PARSE_FAILED_NO_CERTIFICATES`**: the APK is not
  signed (do not install the `*-aligned.apk`).
- **Incompatible signature on reinstall**: ADB rejects it;
  uninstalling the previous version is the developer's manual
  decision (the script never does it).
- **Missing Rust target**: `rustup target add aarch64-linux-android`.
- **Missing linker for the API level**: use a
  `KAIRUX_ANDROID_API` with a clang present in the NDK (e.g. 33)
  and check the path before blaming the Cargo configuration.
- **Empty `ANDROID_*` variables**: `build.sh` detects
  `~/Android/Sdk` by default; export them if your SDK lives
  elsewhere.

## Current limitations and pending steps (Native Host)

1. **Unvalidated physical rotation**: the resize/rect/density
   paths exist and are exercised at startup, but rotating the
   phone (portrait↔landscape) requires physical developer
   action; device settings are not changed to simulate it.
2. **Partial insets**: `NativeActivity` only exposes the content
   rect (`onContentRectChanged`); there is no separate API here
   for per-side insets (bars/cutouts/gestures): no fixed values
   are simulated.
3. **Input**: a single primary pointer is followed (no
   multitouch) with drag vertical scroll and capture for
   controls like `Slider`; no fling/inertia or haptics. Keyboard/
   IME **is** implemented: the Java glue
   (`ImeConnection`/`ImeBridge`) feeds commit, composition,
   selection and surrounding deletion to the focused `TextField`.
4. No Gradle on purpose: the direct pipeline (cargo + aapt2 +
   zipalign + apksigner, plus `javac`+`d8` for the host's Java IME
   glue) suffices for now; if the host grows (resources,
   permissions, more JNI/Kotlin), it will be re-evaluated.
