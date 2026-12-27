# Proposal

## Why

A technician who suspects interference, or a remote that does not transmit, cannot see the radio spectrum with Interpres. An RTL-SDR receiver costs little and only receives. The documents left Sub-GHz out of the MVP; Germán asked on 2026-12-26 for the spectrum with the receiver that they already have.

## What Changes

- Recognize RTL-SDR receivers (`0bda:2832` and `0bda:2838`) as a new kind of bus, which only receives.
- Measure the level of a range of frequencies over time, through `rtl_power`, a separate program.
- Show the current level, the maximum and the history, always as relative and uncalibrated levels.
- Reject frequencies outside the range of the tuner, and mark what the receiver itself can produce.
- Save each capture in the session as `espectro-N.csv`, with a published format, and summarize it in the report.
- Commands `radio show` and `radio spectrum`, and a screen in Glossa with a chart and a waterfall.
- A flag, `radio_spectrum`, off by default.
- A decision record: this is the second exception to access through the kernel only, after the logic analyzer.

It does not decode sensors, play audio, identify who transmits or transmit anything. LoRa sensors with a Heltec WiFi LoRa 32 V3 come later, in a change of their own.

## Capabilities

### New Capabilities

- `radio-spectrum`: Measures and records the level of a range of radio frequencies with a receiver that never transmits, without claiming more than it can know.
- `glossa-spectrum`: Shows a spectrum and its history on screen, with its limits in sight.

### Modified Capabilities

None. The rules of `device-access-policy`, `session-format`, `session-report` and `live-data-stream` already cover a new bridge, file and kind of data, and do not change.

## Impact

- Adds `rtl-sdr` (GPL-2.0-only) as an optional dependency that runs as a separate program. Nothing is linked to it nor copied from it.
- Adds a udev rule, a flag, a D-Bus interface, a kind of live data and a file of the session.
- Changes the manual and the wiki, including the page of what the tool cannot do.
- It is outside the MVP: neither the bench nor the PC candidate waits for it.
- Depends on: pc-005, pc-101, pc-203, pc-210, pc-214, pc-306
- PRD references: none; it extends the exception of RF-24 and follows SEG-02
