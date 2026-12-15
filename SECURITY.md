# Security policy

Kairux is pre-1.0 (`0.0.x`). There is no supported-release
policy yet: security fixes land on `main` and reach users
through the distribution pin maintained in `release.toml`.

## Reporting a vulnerability

Please report suspected vulnerabilities privately through
GitHub Security Advisories on this repository
(Repository → Security → Advisories → "Report a
vulnerability") rather than opening a public issue. Do not
attach exploit code to public issues, pull requests, or
discussions.

If GitHub private reporting is unavailable in your region,
open a minimal public issue stating only that a security
report needs a private channel, without any technical
detail, and a maintainer will arrange one.

## Scope

The framework core is the primary scope: the Runtime,
layout and typography engines (including the own TrueType/
OpenType parser), the CPU and Vulkan renderers, and the
native platform hosts under `platforms/`. The CLI, example
applications and the website live in sibling repositories
and have their own reporting paths.

## Hardening already in place

- Zero external crate dependencies in the framework core;
  native APIs and official specification data only.
- Font parsing is fully bounds-checked (checked `Reader`
  on every table read), with per-font byte budgets
  (`MAX_FONT_BYTES`), capped discovery (256 faces, bounded
  traversal with symlink-cycle protection), composite-glyph
  depth/component limits, and adversarial truncation/
  mutation tests.
- Clipboard and other text data are size-bounded
  (`MAX_PASTE_BYTES`, char-boundary truncation); clipboard
  contents are never logged.
- Platform hosts run with least-privilege CI permissions
  and SHA-pinned actions; development signing keys are
  generated outside the repository and never committed.
- Diagnostics snapshot redaction: widget inspector and
  runtime snapshots never expose user text, signal values,
  task payloads, raw widget keys, or device identifiers.

Please do not run untrusted fonts or clipboard contents
in a process you cannot afford to lose while reports are
pending; parser hardening reduces risk but font stacks are
a historically bug-prone surface.
