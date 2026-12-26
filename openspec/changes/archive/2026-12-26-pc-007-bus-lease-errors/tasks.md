# Tasks

## 1. Access

- [x] 1.1 Implement lease and release; verify with two clients and the abrupt death of one.
- [x] 1.2 Implement the per-bus thread and timeout; verify with one simulated bus hanging while another responds.

## 2. Errors

- [x] 2.1 Validate limits before operating; verify each rejection in the bridge table.
- [x] 2.2 Translate errno into errors with suggested actions; verify NACK, timeout, missing device and permission denied.
- [x] 2.3 Document errors in `docs/errors.md`; verify every API code appears there.

## 3. Match the PRD of 2026-12-23

- [x] 3.1 Emit the state signal of each bus; verify acquire, voltage, release, client death, timeout and late return with a second client.
