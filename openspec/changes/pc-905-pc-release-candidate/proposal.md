# Proposal

## Why

The PC stage closes with a version that can be installed, traced to its source and trusted. It is a candidate for 0.1, not 0.1 itself, which also requires the phone and field stages.

## What Changes

- `0.1.0-rc.1` candidate with notes and signature.
- Full run of simulated, hardware and safety tests.
- PC use case checklist.
- List of what is missing for 0.1.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Creates the tag, signed packages and release notes. No new functionality.
- Depends on: pc-001 to pc-904, with pc-302 optional
- PRD references: RNF-13, RNF-23, RNF-24, RNF-33; CU-01 to CU-12 on PC; PRU-20 to PRU-25
