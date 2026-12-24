# Proposal

## Why

M4 is accepted when the complete bench passes on the phone as it does on the PC. It is also the first time that the radios of the MVP's main product are tested.

## What Changes

- Same bench and safety tests on the OnePlus 6.
- CU-01 to CU-12 on the phone, including its radios.
- Measured speeds for the phone.
- M4 report.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Extends `tests/bench/` to run over SSH on the phone.
- Depends on: op6-403, op6-404, op6-405, pc-903, pc-905
- PRD references: M4 and M5 criteria, PRU-04, PRU-11, PRU-13, RNF-01, RNF-13, PRU-20 to PRU-25
