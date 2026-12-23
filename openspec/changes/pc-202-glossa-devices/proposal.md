# Proposal

## Why

The first thing a technician needs is to see what they plugged in and what it can do. This completes CU-01 without a terminal.

## What Changes

- Home screen with bridges, buses, state, voltage and warnings.
- Protocol selector filtered by available bridges.
- Voltage declaration.
- Empty state with next steps.

## Capabilities

### New Capabilities

- `glossa-devices`: Shows connected equipment and guides the user from a protocol to a bridge that can provide it.

### Modified Capabilities

None.

## Impact

- Adds the first Glossa screens. No daemon changes.
- Depends on: pc-201, pc-010
- PRD references: CU-01, RF-02, RF-04, screens 1 and 2
