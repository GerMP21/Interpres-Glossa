# Tasks

## 1. Capture

- [ ] 1.1 Implement detection and execution; verify with the sigrok demo driver.
- [ ] 1.2 Implement options, limits and cancellation; verify no subprocess remains alive.
- [ ] 1.3 Integrate `.sr` and incomplete captures; verify by opening with `sigrok-cli` and PulseView.

## 2. Access

- [ ] 2.1 Add udev rules for before and after firmware loading; verify with real hardware.

## 3. Client

- [ ] 3.1 Add `logic capture`; verify the flag, readable output and JSON.
- [ ] 3.2 Write `docs/protocols/logic-analyzer.md` naming the exception; verify the command with the demo driver.
