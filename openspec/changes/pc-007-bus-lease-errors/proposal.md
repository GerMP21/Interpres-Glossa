# Proposal

## Why

Two clients must not collide on a bus, and a stuck chip must not block the daemon. These guarantees apply to every protocol and must exist before the first one.

## What Changes

- Exclusive bus lease plus observers.
- Per-operation timeout and a degraded bus state.
- Errors with errno, bus and suggested action.
- Early rejection of requests the bridge cannot meet.
- A signal when the state of a bus changes.

## Capabilities

### New Capabilities

- `bus-access`: Coordinates access by several clients to each bus and reports hardware failures precisely without blocking the rest of the system.

### Modified Capabilities

None.

## Impact

- Adds the open, configure, transfer and close cycle to the API, with one work queue per bus.
- Depends on: pc-006
- PRD references: API-05, RF-03, RF-30, RNF-10, RNF-12, API-01
