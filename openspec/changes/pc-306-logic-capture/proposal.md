# Proposal

## Why

When two chips do not understand each other, one needs to see the signal. The logic analyzer is the only declared exception to kernel-only access and must stay contained.

## What Changes

- Capture with FX2 analyzers through sigrok.
- Channels, sample rate, duration and simple trigger.
- `.sr` files in the session.
- `logic capture` command.

## Capabilities

### New Capabilities

- `logic-capture`: Captures digital signals with supported USB analyzers and saves only actual samples in sigrok format.

### Modified Capabilities

None.

## Impact

- Adds `sigrok-cli`, `libsigrok` and `sigrok-firmware-fx2lafw` as optional dependencies, plus a udev rule.
- Depends on: pc-008, pc-005, pc-101, pc-214
- PRD references: RF-24, SEG-02, `logic_analyzer` flag
