# Proposal

## Why

The speed of an unmarked test pad is usually unknown. Trying typical speeds automatically saves time as long as the tool presents its result as an estimate.

## What Changes

- Passive test of typical speeds.
- Ranked candidates with confidence and a sample.
- `uart detect` command.

## Capabilities

### New Capabilities

- `serial-speed-detection`: Estimates the speed of an unknown serial port by listening only, and shows the evidence so the technician can decide.

### Modified Capabilities

None.

## Impact

- Extends the serial engine and CLI.
- Depends on: pc-102
- PRD references: RF-12, CU-04
