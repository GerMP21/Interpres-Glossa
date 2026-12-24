# Proposal

## Why

A professional tool needs a manual that lets another technician work safely. Each change left its own part; here they become a complete, tested set.

## What Changes

- Manual by protocol and bridge, with wiring and measured limits.
- Safety guide for machinery.
- API and CLI reference generated from code.
- Guided walkthroughs for the PC use cases.
- Examples of real services (EJ-01 to EJ-11), with what each one needs.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Completes `docs/` and adds link and example checks to `just check`.
- Depends on: pc-213, pc-901, pc-903
- PRD references: RNF-31, RNF-32, API-07, SEG-13
