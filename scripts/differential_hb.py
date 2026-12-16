#!/usr/bin/env python3
"""Development-only differential harness vs HarfBuzz hb-shape.

Not part of the build. Finds hb-shape (PATH, $HB_SHAPE, or a
flatpak KDE runtime), shapes the corpus texts with the same
font bytes, and compares against glyph lines produced by the
ignored Rust test `cargo test --test differential -- --ignored
--nocapture` (see tests/differential.rs for the corpus list,
which must stay in sync with CORPUS below).

Usage:
  cargo test --test differential -- --ignored --nocapture > ours.txt
  python3 scripts/differential_hb.py ours.txt [font.ttf]
"""
import glob
import os
import re
import shutil
import subprocess
import sys

FONT_DEFAULT = "lib/assets/fonts/Roboto/static/Roboto-Regular.ttf"

CORPUS = [
    "fi ff ffi office affluent flourish",
    "AVAVA TyPy WAVE",
    "hello world",
    "e\u0301 o\u0308 n\u0303",
    "\u03b1\u03b2\u03b3 \u0391\u0392",
    "\u0410\u0411\u0412",
    "The quick brown fox 12345",
    # KTE.1B canonical-equivalence cases (keep in sync with
    # tests/differential.rs):
    "o\u0308",
    "\u01f4",
    "\u03b1\u0301lia",
    "\u0435\u0308",
    "a\u0301\u0323",
    "\u0301x",
    "\u1100\u1161\u11a8",
    "\u00e9",
    "abc\u05d0\u05d1def",
    "\u05d012abc",
]


def find_hb_shape():
    env = os.environ.get("HB_SHAPE")
    if env and os.path.isfile(env):
        return env
    found = shutil.which("hb-shape")
    if found:
        return found
    for pat in ("/var/lib/flatpak/runtime/**/bin/hb-shape",):
        hits = sorted(glob.glob(pat, recursive=True))
        if hits:
            return hits[-1]
    return None


def hb_shape(hb, font, text):
    out = subprocess.run(
        [hb, font, "--no-glyph-names", "--utf8-clusters", text],
        capture_output=True, text=True, check=True,
    ).stdout.strip()
    # Format: [gid=cluster+advance|gid=cluster+advance:xoff:yoff|...]
    inner = out.strip("[]")
    glyphs = []
    if inner:
        for tok in inner.split("|"):
            m = re.match(r"(\d+)=(\d+)(?:@(-?\d+),(-?\d+))?\+(-?\d+)", tok)
            if not m:
                raise ValueError(f"unparsable hb token {tok!r}")
            gid, cluster, adv = int(m.group(1)), int(m.group(2)), int(m.group(5))
            glyphs.append((gid, cluster, adv))
    return glyphs


def parse_ours(line):
    # OURS "text" -> gid@cluster:adv gid@cluster:adv ...
    parts = line.split(" -> ", 1)
    if len(parts) < 2:
        return []
    out = []
    for tok in parts[1].split():
        m = re.match(r"(\d+)@(\d+):adv(-?\d+)\((-?\d+),(-?\d+)\)", tok)
        if m:
            out.append((int(m.group(1)), int(m.group(2)), int(m.group(3))))
    return out


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    ours_path = sys.argv[1]
    font = sys.argv[2] if len(sys.argv) > 2 else FONT_DEFAULT
    hb = find_hb_shape()
    if hb is None:
        print("hb-shape unavailable (PATH/$HB_SHAPE/flatpak runtime); differential not executed")
        return 3
    ours_lines = [
        line.strip()
        for line in open(ours_path, encoding="utf-8")
        if line.strip().startswith("OURS ")
    ]
    ours = {text: line for text, line in zip(CORPUS, ours_lines)}
    failures = 0
    for text in CORPUS:
        glyphs = hb_shape(hb, font, text)
        ours_line = ours.get(text)
        if ours_line is None:
            print(f"MISSING-OURS {text!r}")
            failures += 1
            continue
        ours_glyphs = parse_ours(ours_line)
        diffs = []
        if len(glyphs) != len(ours_glyphs):
            diffs.append(f"count hb={len(glyphs)} ours={len(ours_glyphs)}")
        for i, (h, o) in enumerate(zip(glyphs, ours_glyphs)):
            if h[0] != o[0] or h[1] != o[1] or abs(h[2] - o[2]) > 1:
                diffs.append(f"[{i}] hb={h} ours={o}")
        if diffs:
            failures += 1
            print(f"DIFF {text!r}:")
            for d in diffs[:6]:
                print(f"  {d}")
        else:
            print(f"MATCH {text!r}: {len(glyphs)} glyphs identical (ids, clusters, advances±1)")
    print(f"hb-shape used: {hb}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
