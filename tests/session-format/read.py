#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Reads sessions with nothing but docs/session-format/README.md.

read.py DIRECTORY...    says what each session has
read.py --check SAMPLES compares every sample with its expected.json
"""

import json
import sys
import tomllib
from pathlib import Path

NEWEST = 2
# They need an intent, and only read.
REQUESTS = ("modbus.read", "flash.identify", "flash.dump", "ble.subscribe")


def read(directory):
    with open(directory / "sesion.toml", "rb") as file:
        metadata = tomllib.load(file)
    if not 1 <= metadata["format"] <= NEWEST:
        sys.exit(f"{directory} uses format {metadata['format']}")
    found = {
        "format": metadata["format"],
        "state": metadata["state"],
        "operations": 0,
        "losses": 0,
        "writes": 0,
        "unknown": 0,
        "problem": None,
    }
    waiting = set()
    lines = (directory / "transacciones.jsonl").read_bytes().split(b"\n")
    # What follows the last line feed is incomplete.
    for number, text in enumerate(lines[:-1], start=1):
        line = json.loads(text)
        if line["seq"] != number:
            found["problem"] = f"line {number}"
            break
        if line["type"] == "intent":
            waiting.add(line["seq"])
        elif line["type"] == "loss":
            found["losses"] += 1
        elif line["type"] == "operation":
            found["operations"] += 1
            found["unknown"] += line["result"] == "unknown"
            if "intent" in line:
                waiting.discard(line["intent"])
                found["writes"] += line["operation"] not in REQUESTS
    found["unknown"] += len(waiting)
    if metadata["state"] != "open" and not found["problem"]:
        for name in ("operations", "losses", "writes"):
            if metadata.get(name, found[name]) != found[name]:
                found["problem"] = f"`{name}` is {metadata[name]}"
    spectra = {path.name: spectrum(path) for path in directory.glob("espectro-*.csv")}
    if spectra:
        found["spectra"] = spectra
    return found


def spectrum(path):
    """Counts the levels and finds the highest one, without the first sweep."""
    sweeps, levels, strongest = set(), 0, None
    lines = path.read_text().split("\n")
    if lines[0] != "sweep,part,parts,time,low_hz,step_hz,samples,levels_db":
        sys.exit(f"{path} is not a spectrum")
    for line in lines[1:-1]:
        number, part, parts, _, low, step, _, values = line.split(",")
        if part == parts:
            sweeps.add(int(number))
        for index, value in enumerate(values.split(" ")):
            levels += 1
            found = (float(value), round(int(low) + index * float(step)))
            if int(number) > 1 and (strongest is None or found > strongest):
                strongest = found
    return {
        "sweeps": len(sweeps),
        "levels": levels,
        "strongest_hz": strongest and strongest[1],
    }


def check(samples):
    expected = json.loads((samples / "expected.json").read_text())
    kinds = {path.name for path in samples.iterdir() if path.is_dir()}
    failed = kinds ^ expected.keys()
    for kind in sorted(kinds & expected.keys()):
        (directory,) = (samples / kind).iterdir()
        found = read(directory)
        if found != expected[kind]:
            failed.add(kind)
            print(f"{kind}: {found}", file=sys.stderr)
    if failed:
        sys.exit(f"not as expected: {', '.join(sorted(failed))}")
    print(f"{len(kinds)} samples are as expected")


if len(sys.argv) == 3 and sys.argv[1] == "--check":
    check(Path(sys.argv[2]))
elif len(sys.argv) > 1:
    for name in sys.argv[1:]:
        print(json.dumps(read(Path(name))))
else:
    sys.exit(__doc__)
