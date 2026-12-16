#!/usr/bin/env python3
"""Generate KTE.1B Unicode normalization tables (Unicode 15.0.0).

Reads the vendored official UCD files under scripts/ucd/15.0.0/,
verifies their SHA-256 checksums against SHA256SUMS, validates
every record, and emits lib/src/typography/unicode_norm_tables.rs
with deterministic (byte-identical on re-run) content.

Stdlib only. No network access. Usage (from the repo root):

    python3 scripts/gen_unicode_norm.py

Sources:
- Canonical combining class and canonical decomposition
  mappings: UnicodeData.txt fields 3 and 5 (mappings without a
  <tag> are canonical; tagged mappings are compatibility and
  are never emitted).
- NFC_QC / NFD_QC = N ranges and Full_Composition_Exclusion:
  DerivedNormalizationProps.txt.
- CompositionExclusions.txt cross-checked against the
  DerivedNormalizationProps Full_Composition_Exclusion set.

Composition pairs are derived (UAX #15 Primary_Composite):
code points whose canonical decomposition has length 2,
excluding Full_Composition_Exclusion code points and Hangul
syllables (handled by the normative algorithm at runtime).
"""

import hashlib
import pathlib
import sys

UNICODE_VERSION = "15.0.0"
MAX_CP = 0x10FFFF
ROOT = pathlib.Path(__file__).resolve().parent.parent
UCD_DIR = ROOT / "scripts" / "ucd" / UNICODE_VERSION
OUTPUT = ROOT / "lib" / "src" / "typography" / "unicode_norm_tables.rs"

INPUTS = [
    "UnicodeData.txt",
    "DerivedNormalizationProps.txt",
    "CompositionExclusions.txt",
]

HANGUL_FIRST = 0xAC00
HANGUL_LAST = 0xD7A3


def fail(msg):
    sys.exit(f"gen_unicode_norm: error: {msg}")


def parse_cp(text, ctx):
    try:
        v = int(text, 16)
    except ValueError:
        fail(f"{ctx}: invalid hex code point {text!r}")
    if not (0 <= v <= MAX_CP):
        fail(f"{ctx}: code point {text!r} out of range 0..10FFFF")
    return v


def parse_range(text, ctx):
    parts = text.strip().split("..")
    if len(parts) == 1:
        cp = parse_cp(parts[0], ctx)
        return cp, cp
    if len(parts) == 2:
        s = parse_cp(parts[0], ctx)
        e = parse_cp(parts[1], ctx)
        if s > e:
            fail(f"{ctx}: reversed range {text!r}")
        return s, e
    fail(f"{ctx}: malformed range {text!r}")


def read_lines(name):
    path = UCD_DIR / name
    if not path.is_file():
        fail(f"missing vendored source {path}")
    return path.read_text(encoding="utf-8").splitlines()


def check_checksums():
    sums_path = UCD_DIR / "SHA256SUMS"
    if not sums_path.is_file():
        fail("missing SHA256SUMS manifest")
    listed = {}
    for line in sums_path.read_text().splitlines():
        line = line.strip()
        if not line:
            continue
        digest, _, fname = line.partition("  ")
        listed[fname] = digest
    for fname in INPUTS:
        if fname not in listed:
            fail(f"{fname} missing from SHA256SUMS")
        data = (UCD_DIR / fname).read_bytes()
        actual = hashlib.sha256(data).hexdigest()
        if actual != listed[fname]:
            fail(f"checksum mismatch for {fname}: expected {listed[fname]}, got {actual}")
    return listed


def parse_unicode_data():
    """Return (ccc nonzero coalesced ranges, canonical decomps)."""
    ccc_by_cp = {}
    decomps = {}
    pending_first = None  # (cp, ccc, decomp, lineno)
    for lineno, raw in enumerate(read_lines("UnicodeData.txt"), 1):
        ctx = f"UnicodeData.txt:{lineno}"
        if not raw.strip():
            continue
        fields = raw.split(";")
        if len(fields) != 15:
            fail(f"{ctx}: expected 15 fields, got {len(fields)}")
        cp = parse_cp(fields[0], ctx)
        name = fields[1]
        ccc = int(fields[3])
        if not (0 <= ccc <= 254):
            fail(f"{ctx}: invalid combining class {ccc}")
        decomp_field = fields[5].strip()
        decomp = None
        if decomp_field and not decomp_field.startswith("<"):
            decomp = tuple(parse_cp(tok, ctx) for tok in decomp_field.split())
            if not decomp:
                fail(f"{ctx}: empty canonical decomposition")
        if name.endswith(", First>"):
            if pending_first is not None:
                fail(f"{ctx}: nested First without Last")
            pending_first = (cp, ccc, decomp, lineno)
            continue
        if name.endswith(", Last>"):
            if pending_first is None:
                fail(f"{ctx}: Last without First")
            first_cp, first_ccc, first_decomp, first_line = pending_first
            pending_first = None
            if ccc != first_ccc or decomp != first_decomp:
                fail(f"{ctx}: First/Last mismatch for range starting line {first_line}")
            for c in range(first_cp, cp + 1):
                if ccc:
                    ccc_by_cp[c] = ccc
                if decomp is not None:
                    decomps[c] = decomp
            continue
        if pending_first is not None:
            fail(f"{ctx}: First at line {pending_first[3]} not followed by Last")
        if ccc:
            ccc_by_cp[cp] = ccc
        if decomp is not None:
            decomps[cp] = decomp
    if pending_first is not None:
        fail(f"UnicodeData.txt: dangling First at line {pending_first[3]}")
    # Coalesce consecutive code points with equal ccc into ranges.
    ranges = []
    for cp in sorted(ccc_by_cp):
        v = ccc_by_cp[cp]
        if ranges and ranges[-1][1] == cp - 1 and ranges[-1][2] == v:
            ranges[-1] = (ranges[-1][0], cp, v)
        else:
            ranges.append((cp, cp, v))
    return ranges, ccc_by_cp, decomps


def parse_derived(write_name):
    """Return (nfc_qc_no ranges, nfd_qc_no ranges, full_exclusion set)."""
    nfc_no = []
    nfd_no = []
    exclusion = set()
    for lineno, raw in enumerate(read_lines("DerivedNormalizationProps.txt"), 1):
        ctx = f"DerivedNormalizationProps.txt:{lineno}"
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        fields = [f.strip() for f in line.split(";")]
        if len(fields) == 2:
            if fields[1] == "Full_Composition_Exclusion":
                s, e = parse_range(fields[0], ctx)
                exclusion.update(range(s, e + 1))
            # Other two-field derived properties (Expands_On_*,
            # Changes_When_*) are out of scope by design.
            continue
        if len(fields) != 3:
            fail(f"{ctx}: expected 2 or 3 fields, got {len(fields)}")
        s, e = parse_range(fields[0], ctx)
        prop, value = fields[1], fields[2]
        if prop == "NFC_QC" and value == "N":
            nfc_no.append((s, e))
        elif prop == "NFD_QC" and value == "N":
            nfd_no.append((s, e))
        elif prop == "NFC_QC" and value in ("Y", "M"):
            pass
        elif prop == "NFD_QC" and value in ("Y", "M"):
            pass
        elif prop == "Full_Composition_Exclusion":
            if value != "Yes":
                fail(f"{ctx}: unexpected Full_Composition_Exclusion value {value!r}")
            exclusion.update(range(s, e + 1))
        elif prop in ("Canonical_Combining_Class", "Decomposition_Mapping"):
            pass  # cross-source duplicates; UnicodeData is authoritative here
        # Other derived properties (NFKC_CF, Changes_When_..., etc.)
        # are out of scope and ignored by design.
        _ = write_name
    return merge_ranges(nfc_no), merge_ranges(nfd_no), exclusion


def merge_ranges(ranges):
    out = []
    for s, e in sorted(ranges):
        if out and s <= out[-1][1] + 1:
            out[-1] = (out[-1][0], max(out[-1][1], e))
        else:
            out.append((s, e))
    return out


def parse_composition_exclusions():
    excluded = set()
    for lineno, raw in enumerate(read_lines("CompositionExclusions.txt"), 1):
        ctx = f"CompositionExclusions.txt:{lineno}"
        line = raw.split("#", 1)[0].strip()
        if not line:
            continue
        first = line.split(";", 1)[0].strip()
        s, e = parse_range(first, ctx)
        if s != e:
            fail(f"{ctx}: CompositionExclusions entries are single code points")
        excluded.add(s)
    return excluded


def main():
    sums = check_checksums()
    ccc_ranges, ccc_by_cp, decomps = parse_unicode_data()
    nfc_no, nfd_no, dnp_exclusion = parse_derived("DerivedNormalizationProps.txt")
    file_exclusion = parse_composition_exclusions()
    # UAX #15 derivation: Full_Composition_Exclusion =
    # CompositionExclusions.txt (script specifics) + singleton
    # decompositions + non-starter decompositions (first
    # element has ccc != 0). Cross-check the derived set
    # against DerivedNormalizationProps.txt exactly.
    derived_exclusion = set(file_exclusion)
    for cp, d in decomps.items():
        if len(d) == 1 or ccc_by_cp.get(d[0], 0) != 0:
            derived_exclusion.add(cp)
    if dnp_exclusion != derived_exclusion:
        diff = sorted(dnp_exclusion ^ derived_exclusion)
        shown = [f"U+{c:04X}" for c in diff[:10]]
        fail(
            "derived Full_Composition_Exclusion mismatch vs "
            f"DerivedNormalizationProps.txt: {shown}"
        )

    def ccc_of(cp):
        return ccc_by_cp.get(cp, 0)

    # Composition pairs (Primary_Composite derivation).
    pairs = []
    seen_keys = {}
    for cp in sorted(decomps):
        d = decomps[cp]
        if len(d) != 2:
            continue
        if cp in dnp_exclusion:
            continue
        if HANGUL_FIRST <= cp <= HANGUL_LAST:
            continue  # algorithmic at runtime
        if ccc_of(d[0]) != 0:
            fail(f"U+{cp:04X}: length-2 canonical decomposition starts with non-starter U+{d[0]:04X}")
        key = (d[0], d[1])
        if key in seen_keys:
            fail(f"duplicate composition pair {key} for U+{cp:04X} and U+{seen_keys[key]:04X}")
        seen_keys[key] = cp
        pairs.append((d[0], d[1], cp))
    pairs.sort()

    # Decomposition DAG diagnostics (bounds documentation).
    max_depth = 0
    max_expansion = 0
    depth_memo = {}

    def depth(cp):
        if cp in depth_memo:
            return depth_memo[cp]
        if cp not in decomps:
            depth_memo[cp] = 0
            return 0
        v = 1 + max(depth(c) for c in decomps[cp])
        depth_memo[cp] = v
        return v

    for cp, d in decomps.items():
        max_depth = max(max_depth, depth(cp))
        # Fully expanded length (recursive).
        def expanded_len(c, seen=frozenset()):
            if c not in decomps or c in seen:
                return 1
            return sum(expanded_len(x, seen | {c}) for x in decomps[c])

        max_expansion = max(max_expansion, expanded_len(cp))

    # Flat decomp storage.
    decomp_keys = []
    decomp_values = []
    for cp in sorted(decomps):
        d = decomps[cp]
        decomp_keys.append((cp, len(decomp_values), len(d)))
        decomp_values.extend(d)

    lines = []
    lines.append("//! Unicode 15.0.0 normalization tables (KTE.1B).")
    lines.append("//!")
    lines.append("//! Generated by `scripts/gen_unicode_norm.py` from the")
    lines.append("//! vendored official Unicode 15.0.0 UCD files under")
    lines.append("//! `scripts/ucd/15.0.0/` (checksums in `SHA256SUMS` there).")
    lines.append("//! Do not edit by hand; regenerate and review the diff.")
    lines.append("//!")
    lines.append("//! Unicode data and software are provided under the Unicode")
    lines.append("//! License Agreement (see `scripts/ucd/15.0.0/UNICODE-LICENSE.txt`).")
    lines.append("//!")
    lines.append("//! Input integrity (SHA-256 of vendored sources):")
    for fname in INPUTS:
        lines.append(f"//!   {fname}: {sums[fname]}")
    lines.append("//!")
    lines.append("//! Canonical combining classes are sparse ranges with")
    lines.append("//! ccc != 0 (default 0 omitted). Decomposition keys are")
    lines.append("//! sorted by code point and index DECOMP_VALUES; only")
    lines.append("//! canonical mappings are present (compatibility")
    lines.append("//! mappings are excluded by construction). Composition")
    lines.append("//! pairs are sorted by (starter, combining class char,")
    lines.append("//! composite) and exclude Full_Composition_Exclusion")
    lines.append("//! code points and Hangul syllables (algorithmic).")
    lines.append("")

    lines.append(f"/// Canonical combining class ranges with ccc != 0 ({len(ccc_ranges)}).")
    lines.append("pub(super) const CCC_RANGES: &[(u32, u32, u8)] = &[")
    for s, e, v in ccc_ranges:
        lines.append(f"    (0x{s:X}, 0x{e:X}, {v}),")
    lines.append("];")
    lines.append("")

    lines.append(f"/// Canonical decomposition keys (cp, offset, len) sorted by cp ({len(decomp_keys)}).")
    lines.append("pub(super) const DECOMP_KEYS: &[(u32, u32, u16)] = &[")
    for cp, off, ln in decomp_keys:
        lines.append(f"    (0x{cp:X}, {off}, {ln}),")
    lines.append("];")
    lines.append("")

    lines.append(f"/// Flat canonical decomposition targets ({len(decomp_values)} scalars).")
    lines.append("pub(super) const DECOMP_VALUES: &[u32] = &[")
    for i in range(0, len(decomp_values), 8):
        chunk = ", ".join(f"0x{v:X}" for v in decomp_values[i:i + 8])
        lines.append(f"    {chunk},")
    lines.append("];")
    lines.append("")

    lines.append(f"/// Canonical composition pairs (starter, second, composite) ({len(pairs)}).")
    lines.append("pub(super) const COMPOSE_PAIRS: &[(u32, u32, u32)] = &[")
    for a, b, c in pairs:
        lines.append(f"    (0x{a:X}, 0x{b:X}, 0x{c:X}),")
    lines.append("];")
    lines.append("")

    lines.append(f"/// Code points with NFC_QC = N ({len(nfc_no)} ranges).")
    lines.append("pub(super) const NFC_QC_NO_RANGES: &[(u32, u32)] = &[")
    for s, e in nfc_no:
        lines.append(f"    (0x{s:X}, 0x{e:X}),")
    lines.append("];")
    lines.append("")

    lines.append(f"/// Code points with NFD_QC = N ({len(nfd_no)} ranges).")
    lines.append("pub(super) const NFD_QC_NO_RANGES: &[(u32, u32)] = &[")
    for s, e in nfd_no:
        lines.append(f"    (0x{s:X}, 0x{e:X}),")
    lines.append("];")
    lines.append("")

    OUTPUT.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"gen_unicode_norm: wrote {OUTPUT.relative_to(ROOT)}")
    print(f"  CCC ranges: {len(ccc_ranges)}")
    print(f"  canonical decompositions: {len(decomp_keys)} ({len(decomp_values)} target scalars)")
    print(f"  composition pairs: {len(pairs)}")
    print(f"  NFC_QC=N ranges: {len(nfc_no)}  NFD_QC=N ranges: {len(nfd_no)}")
    print(f"  full composition exclusions: {len(dnp_exclusion)}")
    print(f"  decomposition DAG max depth: {max_depth}, max full expansion: {max_expansion}")


if __name__ == "__main__":
    main()
