# Proposal

## Why

D-Bus cannot carry thousands of frames per second. UART, CAN and captures need a separate channel that reports every loss before live views are built on top.

## What Changes

- Unix socket passed to the client by descriptor over D-Bus.
- Versioned binary format with sequence numbers.
- Loss counters per source and client.
- Load test in Docker.

## Capabilities

### New Capabilities

- `live-data-stream`: Delivers high-rate live data to several clients and makes any loss visible, without letting a slow client affect the daemon.

### Modified Capabilities

None.

## Impact

- Extends the API and adds a stream reader to the shared client library.
- Depends on: pc-008
- PRD references: API-02, RNF-03, PRU-06, SES-03
