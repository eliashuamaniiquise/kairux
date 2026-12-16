# Distribution and release compatibility contract (M06.2.1)

This document defines how a framework tree becomes the revision that
the CLI and the web project generator pin into generated applications.
It records evidence gathered during M06.2.1; it does not publish
anything by itself.

## Version reconciliation (evidence)

- The remote `main` branch of `kairuxdev/kairux` carried package
  manifest version `0.1.0` for `kairux` and `kairux-macros`.
- The same value was introduced as the initial development manifest
  version and was never recorded by a Git tag or a GitHub release:
  the tags and releases listings for the framework and CLI repositories
  were empty when audited. `0.1.0` therefore identifies a development
  manifest state, not a published release that must be preserved.
- The intended baseline for this distribution line is `0.0.2` for both
  the framework package (`kairux`, `kairux-macros`, and the standalone
  Android host/probe crates) and the CLI package (`kairux-cli`).
  Generated applications keep their own version, defaulting to
  `0.0.0`. No version is incremented automatically during development.
- No existing tag is rewritten and no tag is created by this phase.

## Canonical contract

`release.toml` at the repository root is the single authoritative
compatibility record. It contains only:

- `framework_version`: the `kairux` package version.
- `framework_revision`: the full Git revision of the framework
  library/platform tree that consumers pin.
- `compatible_cli_version`: the CLI package version verified against
  that tree.
- `template_schema`: the `kairux.toml` schema the templates emit (2).
- `minimum_rust_version`: the edition/let-chain floor (1.88).
  Verified with Rust 1.88.0 (`cargo test --workspace --all-targets`
  green on Linux) during final acceptance; the CI `msrv` job keeps
  the declared minimum checked continuously.
- `supported_platforms` / `unsupported_platforms`: platform targets
  with a native host. `ios` remains unsupported because no iOS host
  exists yet.

Self-reference rule: a commit cannot contain its own hash. The
contract therefore records the revision of the library/platform tree
immediately before the metadata-only contract commit. Consumers pin
that tree; the contract commit changes documentation and metadata
only, never library or platform source.

The CLI (`src/main.rs` constants, its `Cargo.toml` dependency and
`Cargo.lock`) and the web generator (`src/lib/project.js`) carry
projections of this contract because each repository must resolve
independently. Their tests assert the projected revision and version,
and the CLI/web test suites compare against a sibling `release.toml`
when one is present. Update the contract first, then the projections,
in the same release preparation.

## Dependency rule

Generated applications depend on the framework by exact Git revision:

```toml
[dependencies]
kairux = { version = "0.0.2", git = "https://github.com/kairuxdev/kairux.git", rev = "<full verified SHA>" }
```

Rules:

- No moving branch reference (`branch = "main"`) by default.
- No machine-specific `path` dependency by default.
- `KAIRUX_ROOT` (CLI) or an explicitly entered SDK path (web) enables
  local-checkout mode for framework development only. That mode writes
  the local path once, TOML-escaped exactly once.
- `Cargo.lock` is preserved. Updating or reinstalling the CLI never
  rewrites an existing application's manifest or lockfile; migration
  is explicit (see below).
- A revision may be referenced only after it is reachable from the
  public remote. CI must fail rather than accept an inaccessible
  revision; local `paths` overrides are development aids, not release
  evidence.

## Platform resources

Android packaging and hot reload need framework sources outside Cargo
dependency resolution (`platforms/android/build.sh`, host sources).
The CLI resolves those resources from the same pinned revision into a
revision-specific data cache (`kairux-<full revision>` under the
platform data directory) by cloning the framework repository and
checking out the exact revision, then verifying `HEAD`. It never
guesses Cargo's internal Git checkout directory names, and it never
mixes resources from one revision with a library from another.
`KAIRUX_ROOT` overrides the cache with an explicit local checkout for
development. A Git dependency alone is not evidence that Android
packaging works; the physical-device path remains subject to the
mobile validation policy.

## Legacy CLI installation migration

Older framework trees contained a `kairux` binary target, so a legacy
binary named `kairux` may have been installed from package `kairux`
(version `0.1.0`). The current framework package has no binary target;
the executable is owned by package `kairux-cli`. To migrate without
touching application projects or checkouts:

```bash
cargo uninstall kairux        # legacy framework-owned binary, if present
cargo install --git https://github.com/kairuxdev/kairux-cli.git --locked
kairux --version
```

`cargo uninstall kairux-cli` removes the current CLI the same way.
Neither command deletes projects, framework checkouts or user
configuration.

## Application migration

Projects generated before this contract may contain an absolute
`path` dependency, a double-escaped Windows path (for example an
extended-length `\\?\C:\...` prefix), or a revision that is not
publicly reachable. Migration is explicit and preserves application
source, package identity and application version:

```bash
cd my-app
kairux migrate            # rewrites only the kairux dependency entries
cargo metadata --format-version 1 --no-deps
cargo check
```

`kairux migrate` replaces the `kairux` dependency in `Cargo.toml` and
the matching `[packages] kairux` entry in `kairux.toml` with the
canonical pinned Git dependency, validates the manifest, and restores
the originals if validation fails. It does not edit `lib/` sources and
does not update `Cargo.lock` silently; run Cargo normally and commit
the resulting lockfile. Removing the local `paths` override for
`kairux` in `~/.cargo/config.toml` is only needed to leave
framework-development mode.

## Release build profile recommendation (KPA-09B)

Consumer workspaces compile Kairux with their own profile
(dependency profiles do not propagate). The measured
recommendation is thin LTO with the default optimization
level and unwind panic strategy:

```toml
[profile.release]
lto = "thin"
```

On the framework bench it cut binary size ~6% at neutral
build time and runtime (checksums unchanged); fat LTO and
`codegen-units = 1` cost more compile time for no consistent
gain. Do not set `target-cpu=native`: distribution binaries
stay portable and AVX2/NEON dispatch remains runtime-detected
with scalar fallback. Framework project builds through
`platforms/android/build.sh` additionally strip the packaged
native library copy (~21% smaller `.so`, dynamic exports
preserved) while keeping the unstripped cargo output for
crash symbolication. PGO was evaluated and deferred: it
works mechanically (instrumented build, training run,
`llvm-profdata merge`, `profile-use`) but showed no
measurable gain here, and a machine-specific profile must
never become the universal default.

## Android manifest contract (M06.9E)

One canonical secure-defaults contract is shared by the
framework host/probe manifests and every CLI-generated
application manifest. `kairux build/run` only synchronizes
package, version and label from `kairux.toml`; the generated
`android/AndroidManifest.xml` (and
`android/res/xml/data_extraction_rules.xml`) are owned by the
application project — edit them there for app-specific
needs (extra components, permissions an app truly requires,
network security config). Secure defaults:

| Attribute | Default | Rationale |
|---|---|---|
| `android:allowBackup` | `false` | No cloud backup of app data (pre-API-31 behavior made explicit). |
| `android:dataExtractionRules` | `@xml/data_extraction_rules` excluding `root` for both cloud-backup and device-transfer | On targetSdk 31+, `allowBackup=false` alone does not stop device-to-device transfer on all OEMs; the rules file disables both modes entirely. |
| `android:debuggable` | `false` | Release packaging; debug builds through `build.sh run` pass aapt2 `--debug-mode` and stay debuggable without weakening release manifests. |
| `android:usesCleartextTraffic` | `false` | No cleartext HTTP by default; apps needing it opt in explicitly in their own manifest/network-security config. Debug networking is unaffected for apps that declare it. |
| Permissions | none | Framework/CLI apps require none by default (no network, storage, or device APIs beyond the window itself). |
| Launcher activity | `exported=true`, `launchMode="singleTask"`, MAIN/LAUNCHER only | Required for reinstall/launch behavior on targetSdk 31+; no other exported components, services, receivers or providers. Incoming intents beyond the launcher are never solicited. |
| `uses-sdk` | minSdk 33 / targetSdk 33 | See SDK decision below. |

Framework standalone builds (`build.sh host|probe`) compile
the crate-local `res/` (canonical
`data_extraction_rules.xml`); project builds use the
project's `android/res/` (project wins; never both, to avoid
duplicate resource definitions).

SDK decision (deferred upgrade): compileSdk already tracks
the installed SDK (35 default). Raising targetSdk 33 -> 35
was evaluated against official Android 15 behavior changes
and deferred: enforced edge-to-edge changes window/content-
rect semantics for `NativeActivity` in ways that require an
Android 15 physical device to validate (project policy
forbids emulators for mobile validation; the authorized
device runs Android 13), and 16 KB page-size generation
likewise lacks a validation device here. This is unrelated
to Google Play's target requirements. Developers with
suitable hardware can raise it today via
`KAIRUX_ANDROID_TARGET_SDK` (and the manifest declaration).

CLI cache integrity (companion contract, kairux-cli
`811a190`): the managed revision cache is reused only when
its working tree is clean (see findings H-05 for the exact
checks and residual same-user race limitation). Explicit
`KAIRUX_ROOT` checkouts remain the trusted local-development
mode and are not integrity-checked.

## Publication sequence (owner-authorized)

Publication is blocked on explicit owner authorization. The safe
order is:

1. Push the framework commit that `release.toml` references
   (`framework_revision`), then the contract commit.
2. Verify a clean Cargo resolution of that exact revision from an
   empty cache.
3. Push the CLI commit that pins the same revision and passes
   installation, generation and `cargo check` against the public
   revision (no local `paths` override).
4. Push the web commit referencing the same contract, after
   `npm test` and `npm run build` pass.
5. Only then consider a version tag/release. Creating either needs
   separate explicit authorization and must never rewrite an existing
   published tag.

## Candidate transition (0.0.3, KRA.2)

Local candidate state (not yet distributed): package
manifests are bumped to 0.0.3 while `release.toml` still
records the published 0.0.2 contract (`31c1440`). The CI
contract-validation step therefore reports the expected
one-step mismatch until the publication sequence updates
`release.toml` to the publicly reachable 0.0.3 revision
(metadata commit recording that exact source revision).
Do not weaken the validation step to hide this; do not
point `release.toml` at an unreachable revision.

## Formatting status

Updated 2026-12-16 (KRA.2): the framework tree IS
rustfmt-clean under the pinned toolchain and the CI
rustfmt step is blocking. (Historical note: at the 0.0.2
distribution the tree was not yet fmt-clean — 92 files —
and normalization was deliberately deferred to a
dedicated mechanical pass, since completed.)
