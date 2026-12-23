# Proposal

## Why

The product promises only what it measured. Until this change every effective speed is marked `unmeasured`; here they get values from the bench.

## What Changes

- Speed measurement for I2C, SPI, UART, CAN and logic capture.
- One thousand consecutive transactions on every bridge.
- Power consumption of the daemon at rest and capturing on the laptop.
- Versioned results incorporated in the bridge table.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Extends `tests/bench/`, the bridge table and `docs/bridges.md`.
- Depends on: pc-111, pc-304, pc-305, pc-306, pc-901
- PRD references: RNF-01, RNF-03, RNF-04, RNF-13, PRU-10, PRU-12, PRU-13
