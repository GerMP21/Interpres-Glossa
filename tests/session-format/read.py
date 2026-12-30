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
REQUESTS = ("modbus.read", "flash.identify", "flash.dump", "ble.subscribe", "lora.open", "onewire.search", "onewire.measure")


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
    waiting, records = set(), []
    lines = (directory / "transacciones.jsonl").read_bytes().split(b"\n")
    # What follows the last line feed is incomplete.
    for number, text in enumerate(lines[:-1], start=1):
        line = json.loads(text)
        if line["seq"] != number:
            found["problem"] = f"line {number}"
            break
        records.append(line)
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
    measured = loops(records)
    if measured:
        found["loops"] = measured
    spectra = {path.name: spectrum(path) for path in directory.glob("espectro-*.csv")}
    if spectra:
        found["spectra"] = spectra
    received = {path.name: sensors(path) for path in directory.glob("sensores-radio-*.jsonl")}
    if received:
        found["sensors"] = received
    received = {path.name: nodes(path) for path in directory.glob("sensores-lora-*.jsonl")}
    if received:
        found["nodes"] = received
    watched = {path.name: edges(path) for path in directory.glob("flancos-*.csv")}
    if watched:
        found["edges"] = watched
    return found


def loops(records):
    """The loops of 4 to 20 mA of analog channels, with their last current."""
    found, now = [], {}
    for line in records:
        if line["type"] != "operation" or line["result"] != "ok":
            continue
        what = line.get("parameters", {})
        place = (line["bus"], what.get("channel"))
        if line["operation"] == "loop.declare" and place[1] is not None:
            resistor = float(what["settings"]["resistor_ohm"])
            if what["corrects"] and place in now:
                now[place]["resistors"].append(resistor)
                continue
            now[place] = {"resistors": [resistor], "readings": 0, "millivolts": None}
            found.append(now[place])
        elif line["operation"] == "adc.read" and place in now:
            details = line["details"]
            known = details["scale_known"] and not details["saturated"]
            now[place]["readings"] += 1
            now[place]["millivolts"] = details["millivolts"] if known else None
    for own in found:
        millivolts = own.pop("millivolts")
        # The last resistor is also for what was read before it was corrected.
        own["last_ma"] = millivolts and round(millivolts / own["resistors"][-1], 3)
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


def sensors(path):
    """Counts the messages, and finds the highest value of each measurement."""
    messages = [json.loads(line) for line in path.read_text().split("\n")[:-1]]
    highest = {}
    for message in messages:
        for value in message["values"]:
            name = f"{value['name']} {value['unit']}"
            highest[name] = max(highest.get(name, value["value"]), value["value"])
    keys = {"/".join(own[name] or "null" for name in ("model", "id", "channel")) for own in messages}
    return {
        "messages": len(messages),
        "unverified": sum(own["check"] is None for own in messages),
        "sensors": sorted(keys),
        "highest": highest,
    }


def nodes(path):
    """Counts the messages of each LoRa node, and those that did not arrive directly."""
    messages = [json.loads(line) for line in path.read_text().split("\n")[:-1]]
    found = {}
    for message in messages:
        own = found.setdefault(message["node"], {"messages": 0, "repeated": 0, "last": {}})
        own["messages"] += 1
        own["repeated"] += bool(message["hops"])
        for value in message["values"]:
            own["last"][f"{value['name']} {value['unit']}"] = value["value"]
    return found


def edges(path):
    """Counts the edges of each line, and the three ways to lose some."""
    lines = path.read_text().split("\n")
    if lines[0] != "time,line,event,lost":
        sys.exit(f"{path} does not have edges")
    found = {"lines": {}, "bridge_lost": 0, "not_stored": 0}
    for text in lines[1:-1]:
        _, line, event, lost = text.split(",")
        if event in ("bridge_lost", "not_stored"):
            found[event] += int(lost)
            continue
        own = found["lines"].setdefault(line, {"rising": 0, "falling": 0, "lost": 0})
        own[event] += 1
        own["lost"] += int(lost)
    return found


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
