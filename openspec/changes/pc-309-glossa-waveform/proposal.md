# Proposal

## Why

Reviewing a capture requires moving through millions of samples smoothly and seeing the decoded message over the signal.

## What Changes

- Waveform view with zoom and pan.
- Decoded annotations over the channels.
- Time measurement between cursors.
- Capture configuration.

## Capabilities

### New Capabilities

- `glossa-waveform`: Displays large logic captures with decoding and time measurement, by touch or keyboard, without loading the interface.

### Modified Capabilities

None.

## Impact

- Adds a custom GTK widget and the analyzer screen.
- Depends on: pc-307, pc-201
- PRD references: GUI-06, RF-24, screen 10
