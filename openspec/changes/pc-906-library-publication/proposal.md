# Proposal

## Why

The two libraries, which depend on nothing else of the project, only serve others if they can be found and trusted. The PRD recommends publishing them on crates.io, but nothing may be published under these names before the trademark search.

## What Changes

- Documentation and examples of `interpres-decoders` and `interpres-client`.
- Check that `interpres-decoders` works without the standard library, for firmware.
- Compatibility check between versions.
- Publication, once Germán approves it.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds examples and checks. It adds no function to the tool.
- Depends on: pc-213, pc-217, pc-307, pc-904, pc-905
- PRD references: Repository (publication is a recommendation), API-01, API-07; lawyer questions 3, 4 and 6
