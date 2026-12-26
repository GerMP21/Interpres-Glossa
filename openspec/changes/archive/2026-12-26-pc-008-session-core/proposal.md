# Proposal

## Why

All activity must be recorded, including M0 writes. The PRD places sessions in M1, but then the first writes would go unrecorded, so this work moves earlier.

## What Changes

- Automatic session when the user has not opened one.
- Versioned `sesion.toml` and `transacciones.jsonl`.
- Loss records and recovery after a crash.
- Commands to open, close and list sessions.

## Capabilities

### New Capabilities

- `session-recording`: Keeps a faithful record of every operation in open formats, including errors and data loss.

### Modified Capabilities

None.

## Impact

- Creates `/var/lib/interpres/sessions` and the session module used by every protocol.
- Depends on: pc-007
- PRD references: SES-01, SES-02, SES-03, SES-07, RF-31, RNF-11
