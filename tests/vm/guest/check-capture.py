#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Checks every sample of a capture of the emulated Pico, whose pins are a counter.

check-capture.py CHANNELS first START      the first sample is this number
check-capture.py CHANNELS before PERCENT   this part is from before 4096

It reads the JSON of `logic capture`.
"""

import json
import sys
import zipfile

channels, what, number = sys.argv[1], sys.argv[2], int(sys.argv[3])
text = sys.stdin.read()
try:
    capture = json.loads(text)["result"]
except (KeyError, ValueError) as error:
    sys.exit(f"it is not the result of a capture: {error!r} in {text!r}")
if capture["samples"] != capture["requested"]:
    print(f"it is not complete: {capture}")
    # Only if Interpres says it too, the caller can repeat it.
    sys.exit(1 if capture["complete"] or not capture["problem"] else 3)
path = f"/var/lib/interpres/sessions/{capture['session']}/{capture['file']}"
with zipfile.ZipFile(path) as file:
    parts = [name for name in file.namelist() if name.startswith("logic-1-")]
    parts.sort(key=lambda name: int(name.rsplit("-", 1)[1]))
    data = b"".join(file.read(name) for name in parts)
values = [int.from_bytes(data[at : at + 2], "little") for at in range(0, len(data), 2)]
if len(values) != capture["samples"]:
    sys.exit(f"the file has {len(values)} samples")
if what == "before":
    part = (4096 - values[0]) * 100 / len(values)
    print(f"{part} % is from before the trigger")
    if abs(part - number) > 1:
        sys.exit(1)
    number = values[0]
mask = sum(1 << int(channel) for channel in channels.split(","))
for place, value in enumerate(values):
    if value & mask != (number + place) & mask:
        sys.exit(f"sample {place} is {value:#x}")
print(f"{len(values)} samples are right, from {number}")
