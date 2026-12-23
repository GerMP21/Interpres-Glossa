# Proposal

## Why

Simulation does not exercise raw transfers, timing or shared pins. M0 can only be accepted with real bridges connected to this PC.

## What Changes

- Bench procedure for the MCP2221 and CP2112.
- CU-01, CU-02 and CU-05 run from the CLI.
- Results recorded with versions and serial numbers.
- An answer to the simultaneous GPIO and ADC question.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds `tests/bench/`. Needs an MCP2221A, CP2112, BME280, pull-up resistors, an LED or a relay with a driver stage, and a multimeter.
- Depends on: pc-001 to pc-015
- PRD references: M0 acceptance; PRU-10, PRU-13, PRU-23, PRU-25
