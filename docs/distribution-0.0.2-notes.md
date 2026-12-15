# Kairux 0.0.2 — distribution update notes

Distribution pin: framework code revision
`31c1440c10a6d43626f122920443e26a5c7390d2` (metadata commit
`a8812903aa40bc2c71f98647ec5d23e59dd08bc2`). CLI:
`kairux-cli@f15da36`. Version stays `0.0.2`; no tag or
GitHub Release is created by this update.

## User-facing release notes (English)

Kairux 0.0.2 distribution update: the SDK now pins the
post-KPA-II framework tree (67 commits past the previous
distribution revision), with no public API breaks known.

Highlights of what changed since the previous pin:

- Own CPU and Vulkan rendering engines with unified span
  fast paths pixel-identical to the general path; exact
  CPU scroll reuse for eligible content (command-equivalence
  verified, damage-repaired). In the eligible scroll
  fixture the total frame time improved 8.9x
  (2,451 µs → 275 µs); this is a fixture result for
  eligible content, not a framework-wide acceleration.
- Compact `View` representation: 672 → 576 bytes (−14%).
- Layout-cache retention fixed for large trees (localized
  updates at ~30k nodes: ~298k → ~31k allocations per
  render in fixture).
- Widget Gallery gains eight Engine Labs with live
  performance, scroll-reuse, graphics, Vulkan, runtime,
  layout, typography and memory diagnostics.
- Native clipboard providers on Windows, Android and X11;
  grapheme-cluster-aware text editing (UAX #29).
- Hardened font discovery/parser (bounded traversal,
  adversarial tests), pinned reproducible toolchain, and
  blocking rustfmt/clippy gates.

Current limitations (unchanged): typography covers Latin,
accents and combining marks with GSUB ligatures and GPOS
kerning — bidirectional text, Arabic/Indic shaping and
color fonts are planned (KTE program), not implemented.
Windows host is implemented but physical MSVC acceptance
is pending; macOS remains a fixed-size pointer-only host;
Linux uses X11 (no native Wayland host yet). The
dashboard workload shows no measured integrated
performance change from this update.

## Website news copy (for the next site update)

"Kairux 0.0.2 SDK synchronization — the distributed SDK
now tracks the KPA-II engine campaign: exact CPU scroll
reuse for eligible content, a 14% smaller View, live
Engine Labs diagnostics in the Widget Gallery, native
clipboard providers and a hardened font stack. Same
zero-dependency, own-engines architecture; same honest
limits: bidi/Arabic/Indic typography is planned (KTE),
Windows physical validation is pending."

## LinkedIn draft

Kairux 0.0.2 distribution update is live. The SDK now
pins the KPA-II framework: exact CPU scroll reuse
(8.9x total frame time in the eligible fixture),
compact View (−14%), eight live Engine Labs in the
Widget Gallery, native clipboard providers, and a
hardened font parser — still zero external dependencies,
own CPU/Vulkan engines, Rust 1.88+. Honest limits stay
honest: bidi typography is next (KTE), Windows physical
acceptance pending.

## X draft

Kairux 0.0.2 SDK sync published: KPA-II engine work
(exact scroll reuse, compact View, Engine Labs, native
clipboards, hardened fonts) is now the distributed SDK.
Zero deps. Own engines. Bidi typography comes next (KTE).

## Discord draft

Distribution update: SDK_REV now points to framework
31c1440. Highlights: eligible-content scroll reuse
(fixture total frame 2,451→275 µs), View 672→576 B,
Engine Labs in the Gallery, X11/Windows/Android
clipboard providers. No API breaks known; version stays
0.0.2. Known limits unchanged (no bidi yet, Windows
physical pending, macOS minimal).

## Website sync checklist (blocked on site WIP)

The website tree currently carries an unrelated
in-progress redesign (untracked modules). Before applying
the copy above: commit or stash that WIP, then refresh
capability copy (Engine Labs, clipboard providers, scroll
reuse scope, compact View), the platform matrix (Windows
implemented/physical pending; X11-only Linux; macOS
minimal) and typography limits (no bidi/Arabic/Indic
claims). Do not publish a partial redesign.
