#!/usr/bin/env python3
"""Deterministic benchmark checksum gate (M09.5, section 6).

Validates that `pipeline_bench` pixel checksums match the
committed expectations in `benches/checksums.txt`. Timing
values are parsed around but never asserted: correctness
gates stay separate from timing-regression gates, and no
absolute time thresholds are introduced here.

Usage:
  python3 scripts/check_bench_checksums.py
      Run the CPU bench and validate its checksums.
  python3 scripts/check_bench_checksums.py --input bench.txt
      Validate captured bench output instead of running it.
  python3 scripts/check_bench_checksums.py --vulkan --require-gpu
      Run the bench with the vulkan feature and require at
      least one executed GPU checksum line (SKIP otherwise).
  python3 scripts/check_bench_checksums.py --input bench.txt --write-expected
      Regenerate benches/checksums.txt from captured output.
      Explicit only: review the diff before committing.

GPU readback checksums are not committed as expectations:
raster coverage at edges may vary by device/driver. With
--require-gpu this script proves GPU execution happened
(checksum lines present); without it, a missing GPU
section is reported as SKIP, never as executed.
"""

import argparse
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
EXPECTED = ROOT / "benches" / "checksums.txt"
CHECKSUM = re.compile(r"checksum=(\d+)")


def parse_checksums(text: str) -> dict:
    """Map bench line labels to checksum values."""
    found = {}
    for line in text.splitlines():
        match = CHECKSUM.search(line)
        if not match:
            continue
        label = line.split(":", 1)[0].strip()
        value = int(match.group(1))
        if label in found and found[label] != value:
            raise ValueError(f"conflicting checksums for {label!r} in one run")
        found[label] = value
    return found


def load_expected(path: pathlib.Path) -> dict:
    expected = {}
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        label, sep, value = line.partition("=")
        if not sep:
            raise ValueError(f"bad expected line: {raw!r}")
        expected[label.strip()] = int(value.strip())
    return expected


def run_bench(vulkan: bool) -> str:
    command = ["cargo", "bench", "--bench", "pipeline_bench"]
    if vulkan:
        command.append("--features")
        command.append("vulkan")
    print(f"running: {' '.join(command)}", file=sys.stderr)
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    sys.stderr.write(result.stderr)
    if result.returncode != 0:
        raise SystemExit(f"bench failed with exit code {result.returncode}")
    return result.stdout


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=pathlib.Path, help="captured bench output")
    parser.add_argument("--vulkan", action="store_true", help="run bench with vulkan feature")
    parser.add_argument("--require-gpu", action="store_true", help="fail unless GPU checksums executed")
    parser.add_argument("--write-expected", action="store_true", help="regenerate expected file (needs --input)")
    args = parser.parse_args()

    if args.write_expected and not args.input:
        parser.error("--write-expected requires --input with captured bench output")

    text = args.input.read_text() if args.input else run_bench(args.vulkan)
    actual = parse_checksums(text)
    gpu_actual = {k: v for k, v in actual.items() if k.startswith("gpu ")}
    cpu_actual = {k: v for k, v in actual.items() if not k.startswith("gpu ")}

    if args.write_expected:
        header = (
            "# Expected pipeline_bench pixel checksums (CPU backend).\n"
            "# Regenerate explicitly with:\n"
            "#   cargo bench --bench pipeline_bench > bench.txt 2>/dev/null\n"
            "#   python3 scripts/check_bench_checksums.py --input bench.txt --write-expected\n"
            "# Review the diff before committing; never auto-update on failure.\n"
        )
        body = "".join(f"{label} = {value}\n" for label, value in sorted(cpu_actual.items()))
        EXPECTED.write_text(header + body)
        print(f"WROTE {EXPECTED} ({len(cpu_actual)} CPU checksums); review the diff")
        return 0

    expected = load_expected(EXPECTED)
    failures = []
    for label, want in sorted(expected.items()):
        got = cpu_actual.get(label)
        if got is None:
            failures.append(f"MISSING {label}")
        elif got != want:
            failures.append(f"MISMATCH {label}: expected {want}, got {got}")
    for label in sorted(set(cpu_actual) - set(expected)):
        failures.append(f"UNEXPECTED {label} = {cpu_actual[label]} (regenerate expected explicitly)")

    gpu_status = "EXECUTED" if gpu_actual else "SKIP (no GPU checksum lines)"
    if args.require_gpu and not gpu_actual:
        failures.append("GPU REQUIRED but no GPU checksum lines executed")

    for failure in failures:
        print(f"FAIL {failure}")
    print(f"GPU {gpu_status}: {len(gpu_actual)} checksum lines")
    if failures:
        print(f"FAIL bench checksums: {len(failures)} problem(s)")
        return 1
    print(f"PASS bench checksums: {len(expected)} CPU entries match; timings not asserted")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
