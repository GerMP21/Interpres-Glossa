# Tasks

## 1. Server

- [x] 1.1 Implement the read interface and server; verify by test that its method list contains only the permitted ones.
- [x] 1.2 Implement TLS, tokens, expiry and revocation; verify each rejection.
- [x] 1.3 Implement interface and address limits; verify with containers on separate Docker networks.

## 2. Streams

- [x] 2.1 Expose live streams with loss counters; verify a slow remote client does not affect the capture.

## 3. Safety

- [x] 3.1 Automate PRU-24 and the network part of PRU-21; verify every write operation and Modbus reading are rejected.
- [x] 3.2 Document threats and use in `docs/remote-access.md`; verify enabling, revoking and disabling.
