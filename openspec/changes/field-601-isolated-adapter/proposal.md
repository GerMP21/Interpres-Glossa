# Proposal

## Why

A tractor has 12 or 24 V, spikes and grounds at different voltages. SEG-13 requires isolation, and nobody may connect the tool to real machinery until a specific adapter has been accepted.

## What Changes

- Choice of isolated CAN and RS-485 adapters.
- Acceptance test on the bench.
- List of accepted adapters in Glossa and the documentation.
- Cables with labeled connectors for J1939, ISOBUS and RS-485.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds `docs/field/adapters.md` and a section in `tests/bench/`. Needs to buy adapters.
- Depends on: pc-111; the rest of the field stage waits for it
- PRD references: SEG-10, SEG-13, M6; open question about the field adapter
