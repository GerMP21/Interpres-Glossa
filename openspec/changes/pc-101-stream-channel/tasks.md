# Tasks

## 1. Channel

- [ ] 1.1 Define the format and its reader; verify round trips, truncated records and unknown types.
- [ ] 1.2 Implement descriptor passing and per-client queues; verify a slow client does not alter another's data.

## 2. Load

- [ ] 2.1 Generate `vcan` traffic in the VM; verify that received plus lost equals sent for each client.
- [ ] 2.2 Document the format in `docs/stream.md`; verify by decoding a sample with an independent script.
