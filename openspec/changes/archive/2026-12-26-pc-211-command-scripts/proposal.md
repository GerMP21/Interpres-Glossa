# Proposal

## Why

Repeating a diagnosis on ten boards should not mean typing it ten times. Glossa can also teach the CLI by showing the equivalent command.

## What Changes

- Script files with sequences, waits and checks.
- Execution from CLI and Glossa.
- Equivalent command shown in Glossa.
- Saving a sequence from the console history.

## Capabilities

### New Capabilities

- `command-scripts`: Saves and repeats bus operation sequences from any client, with the same safety and results as manual use.

### Modified Capabilities

None.

## Impact

- Extends the grammar, CLI and Glossa console.
- Depends on: pc-014, pc-204
- PRD references: RF-34, CLI-07, GUI-08
