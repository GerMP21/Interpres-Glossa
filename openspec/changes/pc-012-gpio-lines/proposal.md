# Proposal

## Why

Switching a relay, reading a button and waiting for a signal are common bench tasks. The kernel already exposes them through `gpiochip` on the MVP bridges.

## What Changes

- Reading, writing and edge monitoring.
- Input by default and safe release.
- `gpio get`, `set` and `watch` commands.

## Capabilities

### New Capabilities

- `gpio-control`: Reads, controls and observes USB bridge GPIO lines, with outputs that become active only after explicit authorization.

### Modified Capabilities

None.

## Impact

- Adds the GPIO engine using `gpiocdev`.
- Depends on: pc-010
- PRD references: RF-13, CU-05
