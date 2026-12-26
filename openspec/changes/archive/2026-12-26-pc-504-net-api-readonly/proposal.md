# Proposal

## Why

Germán needs to see from his computer what the technician captures. That requires a network API that is closed by default and cannot operate hardware.

## What Changes

- JSON-RPC over WebSocket with the read operations.
- Per-client revocable token.
- Local network restriction and visible state.
- Remote live streams.
- Network part of PRU-21, and PRU-24.

## Capabilities

### New Capabilities

- `remote-access`: Exposes a read-only view of Interpres to authorized computers, disabled by default and restricted to the chosen network.

### Modified Capabilities

None.

## Impact

- Adds `tokio-tungstenite`, `tokio-rustls` and `rcgen`, the `net_api` flag and token management.
- Depends on: pc-101, pc-109, pc-110, pc-213, pc-214
- PRD references: API-06, SEG-05, RNF-21, PRU-21, PRU-24, CU-11
