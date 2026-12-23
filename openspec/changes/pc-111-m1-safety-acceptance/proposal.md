# Proposal

## Why

The guarantee of not altering a machine needs electrical evidence. This change closes M1 with adapters, an external analyzer and simulated equipment, before connecting to any real machine.

## What Changes

- Bench for PRU-20, PRU-22, PRU-23 and PRU-25.
- PRU-21 from the CLI and D-Bus; the network part is left for `pc-504`.
- CU-04, CU-06 and CU-07 on hardware.
- Versioned safety report.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Extends `tests/bench/`. Needs two candleLight adapters, an FX2 analyzer, a UART cable, two isolated RS-485 adapters and a Pico or similar board.
- Depends on: pc-016, pc-103, pc-107, pc-109, pc-110
- PRD references: M1 acceptance; PRU-20 to PRU-23, PRU-25; CU-04, CU-06, CU-07
