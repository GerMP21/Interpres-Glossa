# Tasks

## 1. Channel

- [ ] 1.1 Define the format and its reader; verify round trips, truncated records and unknown types.
- [ ] 1.2 Implement descriptor passing and per-client queues; verify a slow client does not alter another's data.

## 2. Load

- [ ] 2.1 Generate high-rate traffic from a fake CAN source in Docker; verify that received plus lost equals sent for each client. The `vcan` run is in `pc-900`.
- [ ] 2.2 Document the format in `docs/stream.md`; verify by decoding a sample with an independent script.
