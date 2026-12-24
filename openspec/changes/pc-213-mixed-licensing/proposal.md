# Proposal

## Why

Germán decided on 2026-12-23 that the tool stays under the GPL, but the decoders and the client library become MIT OR Apache-2.0, so that manufacturers, firmware and other Rust projects can use them. Today both are GPL and also hold parts of the tool. Splitting them now is cheaper than after stage 3 adds more decoders.

## What Changes

- `interpres-proto` becomes `interpres-decoders`, and `interpres-api` becomes `interpres-client`, both MIT OR Apache-2.0.
- New GPL crate `interpres-common` for what belongs to the tool: command syntax, scripts, session files, packages and reports.
- A second `cargo deny` policy that rejects any GPL or LGPL dependency in the two permissive crates.
- CC0-1.0 for sample data, DCO for contributions, and new license texts and README paragraph.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Renames two crates and moves modules. The D-Bus API, the CLI and the session files do not change.
- Depends on: pc-001, pc-211
- PRD references: Licenses, Repository, M0 criterion; RNF-23, RNF-30
