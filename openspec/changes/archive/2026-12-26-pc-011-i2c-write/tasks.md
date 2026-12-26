# Tasks

## 1. Engine

- [x] 1.1 Implement SMBus and raw writes; verify values and messages in the fake adapter; the kernel check is in `pc-900`.
- [x] 1.2 Add memory confirmation and limits; verify 0x4F, 0x50, 0x57 and 0x58.

## 2. Client

- [x] 2.1 Add `i2c write` and `--verify`; verify each attempt appears once in `escrituras.log`.
- [x] 2.2 Extend `docs/protocols/i2c.md`; verify the write examples in Docker.
