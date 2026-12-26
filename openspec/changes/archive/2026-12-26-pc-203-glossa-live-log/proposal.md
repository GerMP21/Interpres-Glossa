# Proposal

## Why

The live log is shared by all the consoles. If it stutters or grows without limit, CAN and UART are unusable on a phone.

## What Changes

- Bounded circular buffer with one update per frame.
- Light list with one label per row.
- Pause, search and visible losses.
- Repeatable smoothness test.

## Capabilities

### New Capabilities

- `glossa-live-log`: Displays high-rate live activity smoothly, with bounded memory and explicit indication of anything not shown.

### Modified Capabilities

None.

## Impact

- Adds a reusable Glossa component and its performance test.
- Depends on: pc-201, pc-101
- PRD references: GUI-05, RNF-02
