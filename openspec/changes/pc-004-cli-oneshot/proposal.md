# Proposal

## Why

The CLI drives the end-to-end tests. Having it early lets every later change be accepted by running a real command.

## What Changes

- One-shot mode with `status` and `capabilities`.
- Human-readable output and `--json`.
- Separate exit codes for bus, permission and usage errors.

## Capabilities

### New Capabilities

- `cli-commands`: Lets users and scripts operate Interpres from a terminal with readable results, stable JSON output and predictable exit codes.

### Modified Capabilities

None.

## Impact

- Creates `crates/cli`. The executable is provisionally named `interpres-cli`.
- Depends on: pc-003
- PRD references: CLI-02, CLI-03, CLI-04
