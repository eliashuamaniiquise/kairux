#!/usr/bin/env python3
"""Generate KTE.1 Unicode property tables (Unicode 15.0.0).

Reads the vendored official UCD files under scripts/ucd/15.0.0/,
verifies their SHA-256 checksums against SHA256SUMS, validates
every record, and emits lib/src/typography/unicode_props_tables.rs
with deterministic (byte-identical on re-run) content.

Stdlib only. No network access. Usage (from the repo root):

    python3 scripts/gen_unicode_props.py

Authoritative sources and precedence:
- Bidi_Class: DerivedBidiClass.txt (extracted/, listing
  UnicodeData.txt field 5 incl. @missing defaults), cross-checked
  against UnicodeData.txt field 5 for every assigned record.
- Script: Scripts.txt (+ @missing Unknown).
- Script_Extensions: ScriptExtensions.txt (fallback to Script
  when absent, per UAX #24 semantics of the @missing directive).
- Joining_Type: DerivedJoiningType.txt (+ @missing U),
  cross-checked against ArabicShaping.txt field 3.
- Joining_Group: ArabicShaping.txt field 4 (default
  No_Joining_Group).
- Bidi_Paired_Bracket / _Type: BidiBrackets.txt fields 1-2 / 3.
- Bidi_Mirrored: UnicodeData.txt field 10 (Y).
- Bidi_Mirroring_Glyph: BidiMirroring.txt (subset of mirrored).
- Line_Break: LineBreak.txt (+ @missing XX).
- East_Asian_Width: EastAsianWidth.txt (+ @missing N).
"""

import hashlib
import pathlib
import sys

UNICODE_VERSION = "15.0.0"
MAX_CP = 0x10FFFF
ROOT = pathlib.Path(__file__).resolve().parent.parent
UCD_DIR = ROOT / "scripts" / "ucd" / UNICODE_VERSION
OUTPUT = ROOT / "lib" / "src" / "typography" / "unicode_props_tables.rs"

# Value-code orders. The Rust enum discriminants in
# unicode_props.rs MUST match these orders; the table tests in
# that module pin representative code points for every value.
BIDI_CODES = [
    "L", "R", "AL", "EN", "ES", "ET", "AN", "CS", "B", "S", "WS",
    "ON", "BN", "NSM", "LRE", "LRO", "RLE", "RLO", "PDF", "LRI",
    "RLI", "FSI", "PDI",
]
BIDI_NAMES = [
    "Left_To_Right", "Right_To_Left", "Arabic_Letter",
    "European_Number", "European_Separator", "European_Terminator",
    "Arabic_Number", "Common_Separator", "Paragraph_Separator",
    "Segment_Separator", "White_Space", "Other_Neutral",
    "Control", "Nonspacing_Mark", "Left_To_Right_Embedding",
    "Left_To_Right_Override", "Right_To_Left_Embedding",
    "Right_To_Left_Override", "Pop_Directional_Format",
    "Left_To_Right_Isolate", "Right_To_Left_Isolate",
    "First_Strong_Isolate", "Pop_Directional_Isolate",
]
assert len(BIDI_CODES) == len(BIDI_NAMES) == 23

JOINING_CODES = ["U", "C", "D", "L", "R", "T"]
JOINING_NAMES = [
    "Non_Joining", "Join_Causing", "Dual_Joining", "Left_Joining",
    "Right_Joining", "Transparent",
]

LINE_BREAK_CODES = [
    "AI", "AL", "B2", "BA", "BB", "BK", "CB", "CJ", "CL", "CM",
    "CP", "CR", "EB", "EM", "EX", "GL", "H2", "H3", "HL", "HY",
    "ID", "IN", "IS", "JL", "JT", "JV", "LF", "NL", "NS", "NU",
    "OP", "PO", "PR", "QU", "RI", "SA", "SG", "SP", "SY", "WJ",
    "ZW", "ZWJ", "XX",
]

EAW_CODES = ["N", "Na", "W", "F", "H", "A"]
EAW_NAMES = [
    "Neutral", "Narrow", "Wide", "Fullwidth", "Halfwidth", "Ambiguous",
]

BRACKET_TYPE_CODES = ["o", "c", "n"]


def fail(msg):
    sys.exit(f"gen_unicode_props: error: {msg}")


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
    for line in sums_path.read_text().splitlines():
        line = line.strip()
        if not line:
            continue
        digest, _, fname = line.partition("  ")
        data = (UCD_DIR / fname).read_bytes()
        actual = hashlib.sha256(data).hexdigest()
        if actual != digest:
            fail(f"checksum mismatch for {fname}: expected {digest}, got {actual}")
    return sums_path.read_text()


def parse_property_file(name, value_index=1):
    """Return (explicit [(s,e,value)], missing [(s,e,value)] in file order)."""
    explicit = []
    missing = []
    for lineno, raw in enumerate(read_lines(name), 1):
        ctx = f"{name}:{lineno}"
        if raw.startswith("# @missing:"):
            body = raw[len("# @missing:"):].strip()
            rng, sep, val = body.partition(";")
            if not sep:
                fail(f"{ctx}: malformed @missing")
            s, e = parse_range(rng, ctx)
            missing.append((s, e, val.strip()))
            continue
        code, _, _ = raw.partition("#")
        code = code.strip()
        if not code:
            continue
        fields = [f.strip() for f in code.split(";")]
        if len(fields) <= value_index:
            fail(f"{ctx}: record has too few fields: {raw!r}")
        s, e = parse_range(fields[0], ctx)
        explicit.append((s, e, fields[value_index]))
    explicit.sort()
    for i in range(1, len(explicit)):
        if explicit[i][0] <= explicit[i - 1][1]:
            fail(f"{name}: overlapping explicit records at {explicit[i]}")
    return explicit, missing


def effective_partition(explicit, missing):
    """Overlay @missing (file order, later wins), then explicit.

    Returns a merged, sorted, gap-free partition of 0..=MAX_CP.
    """
    points = {0, MAX_CP + 1}
    for s, e, _ in missing + explicit:
        points.add(s)
        points.add(min(e + 1, MAX_CP + 1))
    bounds = sorted(points)
    # Priority: missing in file order (0..n-1), then explicit (n).
    layers = [(idx, s, e, v) for idx, (s, e, v) in enumerate(missing)]
    layers += [(len(missing), s, e, v) for s, e, v in explicit]

    def value_at(cp):
        best = -1
        best_v = None
        for prio, s, e, v in layers:
            if s <= cp <= e and prio > best:
                best = prio
                best_v = v
        return best_v

    out = []
    for i in range(len(bounds) - 1):
        s = bounds[i]
        e = bounds[i + 1] - 1
        if s > MAX_CP:
            break
        e = min(e, MAX_CP)
        v = value_at(s)
        if v is None:
            fail(f"no value covering U+{s:04X} (incomplete @missing coverage)")
        if out and out[-1][2] == v and out[-1][1] + 1 == s:
            out[-1] = (out[-1][0], e, v)
        else:
            out.append((s, e, v))
    if out[0][0] != 0 or out[-1][1] != MAX_CP:
        fail("effective partition does not cover 0..10FFFF")
    return out


def merge_adjacent(records):
    out = []
    for s, e, v in sorted(records):
        if out and out[-1][2] == v and out[-1][1] + 1 == s:
            out[-1] = (out[-1][0], e, v)
        else:
            out.append((s, e, v))
    return out


def emit_ranges(name, ranges, value_fmt):
    lines = [f"pub(super) const {name}: &[(u32, u32, u8)] = &["]
    for s, e, v in ranges:
        if value_fmt == "u8":
            lines.append(f"    (0x{s:X}, 0x{e:X}, {v}),")
        else:
            lines.append(f"    (0x{s:X}, 0x{e:X}, {v}),")
    lines.append("];")
    return lines


def emit_u32_pairs(name, pairs):
    lines = [f"pub(super) const {name}: &[(u32, u32)] = &["]
    for s, e in pairs:
        lines.append(f"    (0x{s:X}, 0x{e:X}),")
    lines.append("];")
    return lines


def emit_names(name, names):
    lines = [f"pub(super) const {name}: &[&str] = &["]
    for n in names:
        lines.append(f'    "{n}",')
    lines.append("];")
    return lines


def main():
    check_checksums()

    # --- Bidi_Class -------------------------------------------------
    bidi_explicit, bidi_missing_raw = parse_property_file("DerivedBidiClass.txt")
    # @missing lines spell long property names; records use codes.
    long_to_code = dict(zip(BIDI_NAMES, BIDI_CODES))
    bidi_missing = []
    for ms, me, mv in bidi_missing_raw:
        if mv not in long_to_code:
            fail(f"DerivedBidiClass.txt: unexpected @missing value {mv!r}")
        bidi_missing.append((ms, me, long_to_code[mv]))
    for _, _, v in bidi_explicit + bidi_missing:
        if v not in BIDI_CODES:
            fail(f"DerivedBidiClass.txt: unexpected Bidi_Class value {v!r}")
    bidi_code = {c: i for i, c in enumerate(BIDI_CODES)}
    bidi_part = effective_partition(bidi_explicit, bidi_missing)
    bidi_ranges = [(s, e, bidi_code[v]) for s, e, v in bidi_part]

    # --- Script -----------------------------------------------------
    # Scripts.txt spells long names; ScriptExtensions.txt uses the
    # short codes from PropertyValueAliases.txt. Normalize both to
    # long names (display authority) through that alias file.
    sc_alias = {}
    for raw in read_lines("PropertyValueAliases.txt"):
        code, _, _ = raw.partition("#")
        fields = [f.strip() for f in code.split(";")]
        if len(fields) >= 3 and fields[0] == "sc":
            sc_alias[fields[1]] = fields[2]

    def norm_script(v):
        return sc_alias.get(v, v)

    script_explicit_raw, script_missing_raw = parse_property_file("Scripts.txt")
    script_explicit = [(a, b, norm_script(v)) for a, b, v in script_explicit_raw]
    script_missing = [(a, b, norm_script(v)) for a, b, v in script_missing_raw]
    script_values = sorted({v for _, _, v in script_explicit} |
                           {v for _, _, v in script_missing})
    if "Unknown" not in script_values:
        fail("Scripts.txt: @missing Unknown script absent")
    script_id = {name: i for i, name in enumerate(script_values)}
    # sc code per long name (KTE.3A: OpenType tag derivation).
    code_by_long = {}
    for code, long_name in sc_alias.items():
        code_by_long[long_name] = code
    script_codes = []
    for name in script_values:
        code = code_by_long.get(name)
        if code is None:
            fail(f"no sc code for script {name!r} in PropertyValueAliases.txt")
        script_codes.append(code)
    script_part = effective_partition(script_explicit, script_missing)
    script_ranges = [(s, e, script_id[v]) for s, e, v in script_part]

    # --- Script_Extensions ------------------------------------------
    scx_records = []  # (s, e, [script names])
    for lineno, raw in enumerate(read_lines("ScriptExtensions.txt"), 1):
        ctx = f"ScriptExtensions.txt:{lineno}"
        if raw.startswith("# @missing"):
            continue
        code, _, _ = raw.partition("#")
        code = code.strip()
        if not code:
            continue
        fields = [f.strip() for f in code.split(";")]
        if len(fields) < 2:
            fail(f"{ctx}: malformed record")
        s, e = parse_range(fields[0], ctx)
        names = fields[1].split()
        if not names:
            fail(f"{ctx}: empty Script_Extensions value")
        names = [norm_script(n) for n in names]
        for n in names:
            if n not in script_id:
                fail(f"{ctx}: unexpected script name {n!r}")
        scx_records.append((s, e, names))
    scx_records.sort()
    for i in range(1, len(scx_records)):
        if scx_records[i][0] <= scx_records[i - 1][1]:
            fail("ScriptExtensions.txt: overlapping records")
    scx_pool = []
    scx_ranges = []
    for s, e, names in scx_records:
        scx_ranges.append((s, e, len(scx_pool)))
        scx_pool.extend(script_id[n] for n in names)
        scx_pool.append(0xFFFF)
    SENTINEL = 0xFFFF

    # --- Joining_Type -----------------------------------------------
    jt_explicit, jt_missing_raw = parse_property_file("DerivedJoiningType.txt")
    jt_long = dict(zip(JOINING_NAMES, JOINING_CODES))
    jt_missing = []
    for ms, me, mv in jt_missing_raw:
        if mv not in jt_long:
            fail(f"DerivedJoiningType.txt: unexpected @missing value {mv!r}")
        jt_missing.append((ms, me, jt_long[mv]))
    for _, _, v in jt_explicit + jt_missing:
        if v not in JOINING_CODES:
            fail(f"DerivedJoiningType.txt: unexpected value {v!r}")
    jt_code = {c: i for i, c in enumerate(JOINING_CODES)}
    jt_part = effective_partition(jt_explicit, jt_missing)
    jt_ranges = [(s, e, jt_code[v]) for s, e, v in jt_part if v != "U"]

    # --- Joining_Group (ArabicShaping.txt) --------------------------
    group_records = []
    group_values = {"No_Joining_Group"}
    for lineno, raw in enumerate(read_lines("ArabicShaping.txt"), 1):
        ctx = f"ArabicShaping.txt:{lineno}"
        code, _, _ = raw.partition("#")
        code = code.strip()
        if not code:
            continue
        fields = [f.strip() for f in code.split(";")]
        if len(fields) != 4:
            fail(f"{ctx}: expected 4 fields, got {len(fields)}")
        cp = parse_cp(fields[0], ctx)
        jtype = fields[2]
        group = fields[3]
        if jtype not in JOINING_CODES:
            fail(f"{ctx}: unexpected joining type {jtype!r}")
        group_values.add(group)
        group_records.append((cp, cp, group, jtype))
    group_names = sorted(group_values)
    group_id = {n: i for i, n in enumerate(group_names)}
    no_group = group_id["No_Joining_Group"]

    def jt_at(cp):
        for s, e, code in jt_ranges:
            if s <= cp <= e:
                return JOINING_CODES[code]
        return "U"

    for cp, _, group, jtype in group_records:
        if jt_at(cp) != jtype:
            fail(
                f"joining type disagreement at U+{cp:04X}: "
                f"ArabicShaping says {jtype}, DerivedJoiningType says {jt_at(cp)}"
            )
    group_ranges = merge_adjacent(
        [(s, e, group_id[g]) for s, e, g, _ in group_records if group_id[g] != no_group]
    )

    # --- Bidi_Paired_Bracket / Type ---------------------------------
    bracket = {}
    for lineno, raw in enumerate(read_lines("BidiBrackets.txt"), 1):
        ctx = f"BidiBrackets.txt:{lineno}"
        code, _, _ = raw.partition("#")
        code = code.strip()
        if not code:
            continue
        fields = [f.strip() for f in code.split(";")]
        if len(fields) != 3:
            fail(f"{ctx}: expected 3 fields")
        cp = parse_cp(fields[0], ctx)
        pair = parse_cp(fields[1], ctx)
        btype = fields[2]
        if btype not in BRACKET_TYPE_CODES:
            fail(f"{ctx}: unexpected bracket type {btype!r}")
        if cp in bracket:
            fail(f"{ctx}: duplicate paired-bracket record for U+{cp:04X}")
        bracket[cp] = (pair, BRACKET_TYPE_CODES.index(btype))
    complement = {"o": "c", "c": "o", "n": "n"}
    for cp, (pair, tcode) in bracket.items():
        back = bracket.get(pair)
        if back is None or back[0] != cp:
            fail(f"BidiBrackets.txt: asymmetric pair U+{cp:04X} -> U+{pair:04X}")
        if BRACKET_TYPE_CODES[back[1]] != complement[BRACKET_TYPE_CODES[tcode]]:
            fail(f"BidiBrackets.txt: bracket type mismatch for U+{cp:04X}")
    bracket_list = sorted((cp, pair, t) for cp, (pair, t) in bracket.items())

    # --- Bidi_Mirrored + cross-checks (UnicodeData.txt) -------------
    mirrored_set = set()
    ud_records = []  # (s, e, bidi_code_str, mirrored_bool)
    pending_first = None
    for lineno, raw in enumerate(read_lines("UnicodeData.txt"), 1):
        ctx = f"UnicodeData.txt:{lineno}"
        if not raw.strip():
            continue
        fields = raw.split(";")
        if len(fields) != 15:
            fail(f"{ctx}: expected 15 fields, got {len(fields)}")
        cp = parse_cp(fields[0], ctx)
        name = fields[1]
        bidi_field = fields[4].strip()
        mirrored_field = fields[9].strip()
        if mirrored_field not in ("Y", "N", ""):
            fail(f"{ctx}: unexpected Bidi_Mirrored field {mirrored_field!r}")
        if name.endswith(", First>"):
            pending_first = (cp, bidi_field, mirrored_field)
            continue
        if name.endswith(", Last>"):
            if pending_first is None:
                fail(f"{ctx}: Last> without First>")
            s = pending_first[0]
            if pending_first[1:] != (bidi_field, mirrored_field):
                fail(f"{ctx}: First>/Last> field mismatch")
            ud_records.append((s, cp, bidi_field, mirrored_field == "Y"))
            pending_first = None
            continue
        if pending_first is not None:
            fail(f"{ctx}: First> not followed by Last>")
        ud_records.append((cp, cp, bidi_field, mirrored_field == "Y"))
        if mirrored_field == "Y":
            mirrored_set.add(cp)
    if pending_first is not None:
        fail("UnicodeData.txt: unterminated First>/Last> range")
    for s, e, _, mir in ud_records:
        if mir:
            for cp in range(s, e + 1):
                mirrored_set.add(cp)
    # Cross-check Bidi_Class against DerivedBidiClass effective values.
    bidi_by_cp = {}
    for s, e, code in bidi_ranges:
        bidi_by_cp.setdefault("x", []).append((s, e, code))

    def bidi_at(cp):
        for s, e, code in bidi_ranges:
            if s <= cp <= e:
                return BIDI_CODES[code]
        return None

    for s, e, bidi_field, _ in ud_records:
        if bidi_field:
            if bidi_field not in BIDI_CODES:
                fail(f"UnicodeData.txt: unexpected Bidi_Class {bidi_field!r}")
            for probe in {s, e, (s + e) // 2}:
                if bidi_at(probe) != bidi_field:
                    fail(
                        f"Bidi_Class mismatch at U+{probe:04X}: "
                        f"UnicodeData says {bidi_field}, DerivedBidiClass says {bidi_at(probe)}"
                    )
    mirrored_ranges = merge_adjacent([(cp, cp, 0) for cp in sorted(mirrored_set)])
    mirrored_ranges = [(s, e) for s, e, _ in mirrored_ranges]

    # --- Bidi_Mirroring_Glyph ---------------------------------------
    mirroring = []
    for lineno, raw in enumerate(read_lines("BidiMirroring.txt"), 1):
        ctx = f"BidiMirroring.txt:{lineno}"
        code, _, _ = raw.partition("#")
        code = code.strip()
        if not code:
            continue
        fields = [f.strip() for f in code.split(";")]
        if len(fields) != 2:
            fail(f"{ctx}: expected 2 fields")
        cp = parse_cp(fields[0], ctx)
        glyph = parse_cp(fields[1], ctx)
        if cp not in mirrored_set:
            fail(f"{ctx}: mirroring glyph for non-mirrored U+{cp:04X}")
        mirroring.append((cp, glyph))
    mirroring.sort()
    for i in range(1, len(mirroring)):
        if mirroring[i][0] == mirroring[i - 1][0]:
            fail("BidiMirroring.txt: duplicate record")

    # --- Line_Break ---------------------------------------------------
    lb_explicit, lb_missing = parse_property_file("LineBreak.txt")
    for _, _, v in lb_explicit + lb_missing:
        if v not in LINE_BREAK_CODES:
            fail(f"LineBreak.txt: unexpected Line_Break value {v!r}")
    lb_code = {c: i for i, c in enumerate(LINE_BREAK_CODES)}
    lb_part = effective_partition(lb_explicit, lb_missing)
    lb_ranges = [(s, e, lb_code[v]) for s, e, v in lb_part]

    # --- East_Asian_Width ---------------------------------------------
    eaw_explicit, eaw_missing = parse_property_file("EastAsianWidth.txt")
    for _, _, v in eaw_explicit + eaw_missing:
        if v not in EAW_CODES:
            fail(f"EastAsianWidth.txt: unexpected East_Asian_Width value {v!r}")
    eaw_code = {c: i for i, c in enumerate(EAW_CODES)}
    eaw_part = effective_partition(eaw_explicit, eaw_missing)
    eaw_ranges = [(s, e, eaw_code[v]) for s, e, v in eaw_part]

    # --- Emit ----------------------------------------------------------
    sums = {}
    for line in (UCD_DIR / "SHA256SUMS").read_text().splitlines():
        d, _, f = line.partition("  ")
        if f:
            sums[f.strip()] = d.strip()

    out = []
    out.append("//! Unicode 15.0.0 international property tables (KTE.1).")
    out.append("//!")
    out.append("//! Generated by `scripts/gen_unicode_props.py` from the")
    out.append("//! vendored official Unicode 15.0.0 UCD files under")
    out.append("//! `scripts/ucd/15.0.0/` (checksums in `SHA256SUMS` there).")
    out.append("//! Do not edit by hand; regenerate and review the diff.")
    out.append("//!")
    out.append("//! Unicode data and software are provided under the Unicode")
    out.append("//! License Agreement (see `scripts/ucd/15.0.0/UNICODE-LICENSE.txt`).")
    out.append("//!")
    out.append("//! Ranges are sorted, non-overlapping and (where emitted as")
    out.append("//! partitions) cover 0..=0x10FFFF exactly once. Full-coverage")
    out.append("//! tables already fold the files' @missing defaults in; sparse")
    out.append("//! tables omit the property default value.")
    out.append("")
    out.append(f"pub(super) const UNICODE_VERSION: &str = \"{UNICODE_VERSION}\";")
    out.append("")
    out.append("// Input integrity (SHA-256 of vendored sources):")
    for fname in sorted(sums):
        out.append(f"//   {fname}: {sums[fname]}")
    out.append("")
    out.append(f"/// Bidi_Class ranges ({len(bidi_ranges)}), full partition.")
    out += emit_ranges("BIDI_CLASS_RANGES", bidi_ranges, "u8")
    out.append("")
    out += emit_names("BIDI_CLASS_NAMES", BIDI_NAMES)
    out.append("")
    out.append(f"/// Script ranges ({len(script_ranges)}), full partition.")
    out.append("pub(super) const SCRIPT_RANGES: &[(u32, u32, u16)] = &[")
    for s, e, v in script_ranges:
        out.append(f"    (0x{s:X}, 0x{e:X}, {v}),")
    out.append("];")
    out.append("")
    out += emit_names("SCRIPT_NAMES", script_values)
    out.append("")
    out.append("/// PropertyValueAliases `sc` codes aligned with SCRIPT_NAMES")
    out.append("/// (KTE.3A derives OpenType script tags from these).")
    out += emit_names("SCRIPT_CODES", script_codes)
    out.append("")
    out.append(f"/// Script_Extensions ranges ({len(scx_ranges)}); third field is")
    out.append("/// the offset into SCRIPT_EXT_POOL (0xFFFF-terminated lists).")
    out.append("pub(super) const SCRIPT_EXTENSIONS_RANGES: &[(u32, u32, u32)] = &[")
    for s, e, v in scx_ranges:
        out.append(f"    (0x{s:X}, 0x{e:X}, {v}),")
    out.append("];")
    out.append("")
    out.append(f"/// Packed Script_Extensions pool ({len(scx_pool)} entries incl. sentinels).")
    out.append("pub(super) const SCRIPT_EXT_POOL: &[u16] = &[")
    for i in range(0, len(scx_pool), 16):
        chunk = ", ".join(str(v) for v in scx_pool[i:i + 16])
        out.append(f"    {chunk},")
    out.append("];")
    out.append("")
    out.append(f"/// Joining_Type ranges != U ({len(jt_ranges)}); default U.")
    out += emit_ranges("JOINING_TYPE_RANGES", jt_ranges, "u8")
    out.append("")
    out += emit_names("JOINING_TYPE_NAMES", JOINING_NAMES)
    out.append("")
    out.append(f"/// Joining_Group ranges != No_Joining_Group ({len(group_ranges)}).")
    out.append("pub(super) const JOINING_GROUP_RANGES: &[(u32, u32, u16)] = &[")
    for s, e, v in group_ranges:
        out.append(f"    (0x{s:X}, 0x{e:X}, {v}),")
    out.append("];")
    out.append("")
    out += emit_names("JOINING_GROUP_NAMES", group_names)
    out.append("")
    out.append(f"/// Bidi_Paired_Bracket entries ({len(bracket_list)}):")
    out.append("/// (code point, paired code point, Bracket_Type code o=0 c=1 n=2).")
    out.append("pub(super) const BIDI_PAIRED_BRACKET: &[(u32, u32, u8)] = &[")
    for cp, pair, t in bracket_list:
        out.append(f"    (0x{cp:X}, 0x{pair:X}, {t}),")
    out.append("];")
    out.append("")
    out.append(f"/// Bidi_Mirrored=Y ranges ({len(mirrored_ranges)}).")
    out += emit_u32_pairs("BIDI_MIRRORED_RANGES", mirrored_ranges)
    out.append("")
    out.append(f"/// Bidi_Mirroring_Glyph map ({len(mirroring)} entries).")
    out += emit_u32_pairs("BIDI_MIRRORING_GLYPH", mirroring)
    out.append("")
    out.append(f"/// Line_Break ranges ({len(lb_ranges)}), full partition.")
    out += emit_ranges("LINE_BREAK_RANGES", lb_ranges, "u8")
    out.append("")
    out += emit_names("LINE_BREAK_NAMES", LINE_BREAK_CODES)
    out.append("")
    out.append(f"/// East_Asian_Width ranges ({len(eaw_ranges)}), full partition.")
    out += emit_ranges("EAST_ASIAN_WIDTH_RANGES", eaw_ranges, "u8")
    out.append("")
    out += emit_names("EAST_ASIAN_WIDTH_NAMES", EAW_NAMES)
    out.append("")

    text = "\n".join(out)
    OUTPUT.write_text(text, encoding="utf-8")
    print(f"wrote {OUTPUT} ({len(text)} bytes)")
    print(f"BIDI_CLASS_RANGES={len(bidi_ranges)} SCRIPT_RANGES={len(script_ranges)} "
          f"SCX={len(scx_ranges)} pool={len(scx_pool)} JT={len(jt_ranges)} "
          f"JG={len(group_ranges)} pairs={len(bracket_list)} mirrored={len(mirrored_ranges)} "
          f"mirroring={len(mirroring)} LB={len(lb_ranges)} EAW={len(eaw_ranges)}")


if __name__ == "__main__":
    main()
