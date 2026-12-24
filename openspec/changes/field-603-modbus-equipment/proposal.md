# Proposal

## Why

Real Modbus equipment answers late, uses unusual maps and shares its network with a controller. The PRD requires a real one before accepting M6.

## What Changes

- Passive listening on a network with a controller.
- Active reading of one device without another master.
- Map of its registers with units.
- Limits found, in the documentation.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- May correct the Modbus engine and adds a sample map.
- Depends on: field-601, pc-109, pc-208
- PRD references: M6, CU-07, EJ-03, EJ-06, RF-16, SEG-12, SEG-13
