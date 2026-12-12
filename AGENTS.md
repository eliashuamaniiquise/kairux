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
