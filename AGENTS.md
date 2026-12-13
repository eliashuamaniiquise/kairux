# Agent rules for Kairux

## Language rule (permanent)

- Every comment, commit message and piece of project documentation
  must be written in **English**. This includes README files, module
  docs and code comments.
- Legacy Spanish prose is debt: translate it when you touch it, and
  never add new Spanish text to comments, commits or docs.
- The official website (`kairux-web`) defaults to English, with Latin
  American Spanish as a secondary translation.
- In-app UI strings follow each application's existing language; do
  not mix languages inside one screen. (The Widget Gallery UI remains
  Spanish for now — documented exception, not a precedent for docs.)

## License

Dual-licensed under `MIT OR Apache-2.0` (see `LICENSE-MIT` and
`LICENSE-APACHE` at the repo root, declared in `Cargo.toml`).

## Mobile validation policy

- All mobile tests must run exclusively on physical devices.
- Android emulators, AVDs, Genymotion and any virtual device are
  forbidden.
- Detect the connected device with `adb devices -l`.
- Select the physical device explicitly by its ADB serial.
- Never run tests on devices identified as emulators.
- Build for the device's real architecture.
- Install development APKs directly via ADB.
- Run graphical and functional tests on the physical device.
- Capture real screenshots with `adb exec-out screencap`.
- Analyze errors via `adb logcat`.
- Measure performance, memory, stability and consumption on real
  hardware.
- Do not change the phone's configuration, wipe data or uninstall
  apps without authorization.
- If the device is not connected or authorized, document the
  blockage. Never fall back to an emulator.
- Clearly distinguish cross-compilation, linking, installation and
  real on-device execution.
- Do not claim Android is supported until the graphics host and the
  application have been validated on the physical device.
- Keep Kairux's own graphics engine — no WebView, no external
  rendering engines.

## Widget Gallery (permanent rule)

- Every new widget or visual capability added to Kairux must include
  a working demonstration in the Kairux Widget Gallery
  (`lib/src/gallery/`), automated tests, and physical Android
  validation whenever the device is available.
- The gallery is the official test lab: if a capability is not
  demonstrated there, it is not considered finished.

## Working methodology (permanent, Phase M00)

- Work in phases with explicit objectives and acceptance criteria;
  do not drift between phases or start the next one unprompted.
- Audit before modifying a subsystem: verify claims against the
  code, not against previous reports.
- Prioritize root causes over symptoms: fix the engine contract,
  not the visible corner case.
- Avoid duplicate functionality: reuse existing widgets, services
  and events before adding parallel mechanisms.
- Do not hide general errors behind Gallery-specific patches: if
  the Gallery needs a workaround, the framework contract is the
  suspect.
- Do not create new example applications; use the existing Widget
  Gallery and Performance Lab as the test lab.
- Do not write trivial, redundant or context-free tests: prefer
  contract, integration and real-regression tests.
- During implementation, run targeted verification for the change
  being made.
- Run strict test suites at the end of each phase, and bring them
  forward whenever a change touches memory, concurrency, FFI or
  state corruption risk.
- Run full regressions at major milestones.
- Measure performance only with relevant, reproducible scenarios;
  never repeat historical benchmarks without a concrete need.
- Never declare a feature verified without evidence (execution,
  screenshot, dump, or measurement in hand).
- Preserve other people's uncommitted changes; never discard or
  overwrite work that is not yours.
- Never push without explicit authorization in the current turn.

## Zero warnings policy (permanent, M04 baseline `ce005c0`)

Baseline at `ce005c0`: CPU 719 tests passed, Vulkan 762 passed,
rustc 0 warnings, clippy 0 warnings, zero external crate
dependencies. This is the reference HEAD for M04.

- Zero warnings is an acceptance criterion for every phase:
  `cargo check --workspace --all-targets` and
  `cargo clippy --workspace --all-targets -- -D warnings`
  (plus `--features vulkan`) must finish clean.
- Do not introduce new warnings during modernization.
- Do not use global `allow` attributes to hide problems. Lint
  exceptions must be scoped to the item and technically justified
  in a comment next to the attribute.
- Do not delete functional code solely to satisfy a lint.
- During implementation run targeted checks for the change being
  made; reserve full suites for phase end (and whenever a change
  touches memory, concurrency, FFI or state-corruption risk).

