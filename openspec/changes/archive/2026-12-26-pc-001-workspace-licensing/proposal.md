# Proposal

## Why

There is no repository, code or license control yet. The line between GPL-3.0-or-later (user space) and GPL-2.0-only (kernel) must be fixed before the first source file, because correcting it later means auditing the whole history.

## What Changes

- Git repository and Rust workspace with `interpres`, `interpres-api`, `interpres-proto`, `glossa` and `cli`.
- `kernel/`, `packaging/`, `tests/` and `docs/` directories, with a per-directory license table in the README.
- SPDX headers, `LICENSES/` and `reuse lint`.
- One local command that runs formatting, lints, tests, license checks and dependency audits.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Creates the repository root. Requires installing `reuse`, `cargo-deny` and `cargo-audit` (all in the CachyOS repos).
- Depends on: none
- PRD references: RNF-23, RNF-30, RNF-32; Repository and Licenses sections
