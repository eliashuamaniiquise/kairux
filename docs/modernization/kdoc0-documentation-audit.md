# KDOC.0 — Documentation Audit & Architecture

Status: research complete (2026-12-16). Companion to
`kdx0-declarative-vcb.md`. No website changes are made by
this document.

## 1. Current state (measured)

- Deployed: kairux.dev serves the 0.0.3 build (generator
  chunk contains revision `c9de31d…`; CSP header live from
  `vercel.json`; www→apex 308; unknown route 404; HSTS on).
  Lighthouse (automated, generator page): accessibility
  100, best-practices 100, SEO 100. Performance category
  was not run by the tooling; no scores are claimed.
- Local source: Vue 3 + Vite + SSG prerender; routes from
  `src/lib/pages.js` (home, performance, catalog, docs,
  generator, news/activity, vision, roadmap, platforms,
  downloads, community, plus one page per widget example).
- API doc coverage (reproducible probe, 2026-12-16):
  2 211 public items in `lib/src` (`pub fn/struct/enum/
  trait/const/type/mod`), 61.1% with a preceding `///`.
  Remaining undocumented items are concentrated in
  accessor pairs and internal-facing helpers; a per-item
  classification pass is KDOC.5 scope.
- Widget documentation: 62 web examples vs 121 public
  structs in `widgets/` vs 63 registered Gallery demos —
  three different units (see KDX.0 §F-10 disposition in
  KRA.1); no single derived catalog exists yet.

## 2. Onboarding gaps (new-user walkthrough)

Verified against the released CLI 0.0.3 behavior:

1. Obtain CLI: Downloads page must distinguish
   *pending* precompiled binaries from the Cargo path
   (today: honest "in preparation" + Cargo command). ✔
2. Verify download: SHA-256 instructions exist in CLI
   README; website should mirror the two-line check.
3. `kairux doctor` → `kairux setup` sequence: documented
   in CLI README; website Get Started needs the same
   4-step sequence with expected outputs.
4. `kairux new` → understand generated files
   (kairux.toml / Cargo.toml / lib/src/app.rs): generator
   page shows them; a guided first-app tutorial that
   walks each generated file is missing (KDOC.2/6).
5. First view + click + state: today the counter lives in
   Gallery examples, not in a linear tutorial (KDOC.3
   after KDX.1 lands the simplified form).
6. Troubleshooting (linker/Vulkan/PATH/toolchain): no
   dedicated page yet (KDOC.2).

## 3. Information architecture (proposed)

Learn: Installation · First Application · Tutorials ·
Concepts (state, layout, events).
Develop: Declarative syntax (`ui!`) · Views & Components ·
Controllers & Bindings (KDX) · Events · Navigation ·
Services/Tasks · Styling.
Widgets: Layout · Controls · Input · Containers · Text ·
Scrolling · Navigation widgets · Graphics · Spatial.
API Reference: generated from rustdoc (see §5), versioned.
Architecture: Runtime/StateStore · Reactive system ·
Layout · Typography · Composition · Rendering · Mathematics ·
Platforms.
Platform Guides: Linux · Windows · Android · macOS ·
Unsupported (iOS) with per-platform evidence links.
Troubleshooting: installation, toolchain, linking, Vulkan,
macros, runtime.
Community: placeholder route exists; external links only
when official destinations are confirmed by the owner.

Existing URLs preserved; new sections are additive
(`/platforms/`, `/downloads/`, `/community/` already live).

## 4. Widget documentation schema (contract per widget)

Name · category · availability (Released/Experimental/
Planned) · constructor signatures (from source) ·
declarative syntax · properties table (name, type,
default, required) · events · children contract ·
theme/layout behavior · accessibility · state behavior ·
platform limits · basic example (compiles) · advanced
example · source link (pinned revision) · related widgets ·
version introduced. Properties are derived from the macro
registry + builder signatures — never invented; planned
syntax is labeled planned.

## 5. Documentation generation pipeline

Authoritative sources: framework source (rustdoc), macro
registry (`macros/src/registry.rs`), Gallery registry,
`release.toml`, CLI templates/help. Pipeline (dev-only
tooling in the web repo, no production dependencies):

1. `cargo doc --no-deps` HTML is the stable reference
   today (MSRV-safe; no nightly JSON dependency).
   Symbol inventories for the website are extracted by a
   small dev script over rustdoc HTML + registry source —
   deterministic, no syn (same std-only ethos).
2. Widget catalog generated from the Gallery registry
   snapshot committed as data (counts derived, never
   hand-typed).
3. Release contract injected at build time from
   `release.toml` (already the CI pattern via
   KAIRUX_RELEASE_TOML) — the website cannot drift pins.
4. Nightly rustdoc JSON: explicitly **rejected** as a
   requirement (maintenance/reproducibility cost); revisit
   only if HTML extraction proves insufficient.

## 6. Executable examples

Every published example declares: SDK version, features,
platform, complete|partial, expected behavior. Complete
examples compile in CI inside isolated temp projects
against the pinned public revision (the kairux-web parity
test is the working prototype: real CLI generation +
semantic comparison). Partial snippets compile under a
labeled wrapper fixture. Visual examples link to Gallery
captures with provenance (backend, revision, date).
Risk-based: full apps compile on release branches;
snippets compile on doc changes.

## 7. Versioning & search

- Versioned docs: released (0.0.3) is the default;
  development syntax (KDX proposals) appears only under
  an explicit "Development" banner until it ships.
  Canonical URLs stay unversioned for latest-released;
  `/v0.0.3/` reserved for archives. Migration guides are
  permanent (api-migration.md pattern).
- Search: static index generated at build time
  (headings + widget names + API symbols), queried
  client-side; no backend, no paid service, offline
  capable within the SSG bundle. Index size budget:
  headings+symbols only (no full-text bodies).

## 8. Visual experience audit (evidence-bounded)

Captured: home + generator (deployed, 1280-class viewport),
local /platforms/ + /downloads/ (~985px, no horizontal
overflow, 0 console errors). Not captured: exact
360/768/1920 CSS viewports (tooling limit), manual
keyboard walk. Findings: hierarchy and dark theme are
consistent; generator form labels/hints are usable;
capability badges ("Experimental Vulkan") are honest.
Proposals (KDOC.7/8): sticky docs sidebar already present
in WIP — keep; add version selector slot (disabled until
archives exist); keep code copy buttons (present).

## 9. KDOC roadmap

- KDOC.1 Documentation architecture: route freeze,
  schema adoption, catalog derivation script.
- KDOC.2 Released onboarding: install/doctor/setup/first
  app/troubleshooting for 0.0.3 (independent of KDX).
- KDOC.3 Declarative/VCB guides (after KDX.1–5 land).
- KDOC.4 Widget pages from schema (62→all registered).
- KDOC.5 API reference generation (rustdoc pipeline).
- KDOC.6 Complete tutorials (login, searchable list,
  dashboard, navigation) reusing KDX reference apps.
- KDOC.7 Search + navigation polish.
- KDOC.8 Versioned documentation (post-0.0.4).
- KDOC.9 Executable example validation in CI.
- KDOC.10 Architecture documentation + acceptance
  (screenshots at 360/768/1280/1920, manual a11y pass).

## 10. Maintenance policy (proposed permanent rules)

Every new public widget ships docs in the same change;
every declarative property ships a compiling example;
source-breaking changes require migration notes (already
the api-migration.md practice); every release syncs
release.toml projections in all three repos in the same
sequence; experimental features are labeled; platform
claims require evidence records (platforms page);
screenshots must come from actual execution with
provenance; tutorials name their SDK version.
