# Tasks

## 1. Engine

- [ ] 1.1 Implement opening and parameters; verify with `socat` and a fake driver that rejects a speed.
- [ ] 1.2 Implement reception, timestamps and transmission; verify all 256 byte values are preserved.
- [ ] 1.3 Record error counters and their unavailability; verify both cases.

## 2. Client

- [ ] 2.1 Add `uart monitor` and `uart send`; verify that monitoring sends no bytes.
- [ ] 2.2 Write `docs/protocols/uart.md` with TTL, RS-232 and DTR/RTS; verify its commands with pseudoterminals.
