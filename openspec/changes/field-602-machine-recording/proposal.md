# Proposal

## Why

Generated traffic has only what we knew when we wrote it. M6 requires that traffic recorded on a real machine is decoded completely on the bench.

## What Changes

- Procedure and written permission to record on a machine.
- Recordings of at least one J1939 machine and, if possible, one ISOBUS pair.
- Decoding, with everything unknown listed.
- Corrections to decoders and tables.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- May correct `interpres-decoders`. Real recordings stay out of Git unless their owner agrees.
- Depends on: field-601, pc-107, pc-207
- PRD references: M6, CU-06, EJ-01, EJ-04, RF-18, RF-32, SEG-10
