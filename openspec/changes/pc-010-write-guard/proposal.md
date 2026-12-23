# Proposal

## Why

The first write needs permission, a declared voltage and a record the app cannot erase. Solving this once in the daemon keeps each protocol from inventing its own rule.

## What Changes

- Permission levels through polkit.
- Write confirmation once per session.
- Target voltage required before outputs are enabled.
- `escrituras.log` record.

## Capabilities

### New Capabilities

- `write-authorization`: Controls and records every operation that modifies a circuit, applying the same rules to all clients.

### Modified Capabilities

None.

## Impact

- Adds polkit actions, `zbus_polkit` and a single authorization point in the daemon.
- Depends on: pc-008
- PRD references: SEG-04, SEG-14, RF-04, PRU-25
