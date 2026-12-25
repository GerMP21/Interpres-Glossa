# Tasks

## 1. Filter and format

- [x] 1.1 Implement the filter from the Bluetooth specification; verify several devices, reused connection numbers, pairings, unknown and truncated packets.
- [x] 1.2 Write btsnoop and add it to the session format; verify that `btmon` reads the file and that losses are counted.

## 2. Helper

- [x] 2.1 Create the helper and its service; verify its user, its single capability and that only the daemon can reach it.
- [x] 2.2 Connect it to the daemon; verify flag off, start, stop, time limit and a helper that dies, without affecting other buses.
- [x] 2.3 Extend the capability check to both processes; verify that the daemon still has only `CAP_NET_ADMIN`.

## 3. Client

- [x] 3.1 Add `ble capture` and the Glossa button with its warning; verify both languages and the visible capture state.
- [ ] 3.2 Capture an own device on this PC, with another Bluetooth device in use and only with Germán's go-ahead; verify that the other device's address is not in the file.
- [x] 3.3 Document it in `docs/protocols/ble.md` and `docs/security.md`; verify the commands and what is never saved.
