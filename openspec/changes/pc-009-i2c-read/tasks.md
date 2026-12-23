# Tasks

## 1. Engine

- [ ] 1.1 Implement the scan; verify with a fake adapter that it finds 0x76 and recognizes a failing bus; the kernel check is in `pc-900`.
- [ ] 1.2 Implement SMBus and raw reads; verify both with a fake adapter; the kernel check is in `pc-900`.
- [ ] 1.3 Apply per-bridge limits; verify the MCP2221 and CP2112 cases.

## 2. Client

- [ ] 2.1 Add `i2c scan` and `i2c read`; verify readable output, JSON and the session record.
- [ ] 2.2 Write `docs/protocols/i2c.md` with wiring and scan risks; verify its commands against the fake adapter.
