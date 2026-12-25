# Tasks

## 1. Engine

- [x] 1.1 Implement scanning and radio states; verify present, off, blocked and missing.
- [x] 1.2 Implement GATT, reading and subscriptions; verify against the fake BlueZ service; `btvirt` is in `pc-900`.
- [x] 1.3 Record operations; verify order and bytes in the session.

## 2. Client

- [x] 2.1 Add the four commands; verify readable and JSON output.
- [ ] 2.2 Test with a real BLE device on this PC; verify scan, read and disconnection.
- [x] 2.3 Write `docs/protocols/ble.md` with the subscription's effect; verify the commands.
