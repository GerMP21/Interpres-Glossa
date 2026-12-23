# Proposal

## Why

People who work with buses already know the short Bus Pirate style syntax. It lets them build a transfer in seconds without remembering long options.

## What Changes

- Interactive mode with syntax such as `[0x50 0x00 r:8]`.
- Documented grammar and errors with positions.
- Per-protocol help and completion.

## Capabilities

### New Capabilities

- `cli-interactive`: Expresses bus transfers in a short interactive syntax, under the same safety rules as every other client.

### Modified Capabilities

None.

## Impact

- Adds a parser to `interpres-proto` and interactive mode to the CLI.
- Depends on: pc-011, pc-012, pc-013
- PRD references: CLI-01, CLI-04, CLI-06
