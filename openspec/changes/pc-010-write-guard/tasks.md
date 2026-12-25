# Tasks

## 1. Authorization

- [x] 1.1 Create polkit actions and per-session grants; verify accept, deny, second write and session close.
- [x] 1.2 Register the CLI text agent; verify over SSH or in a terminal without a graphical agent. *`just vm-test password`, 2026-12-25: a login over SSH with the real polkit. It found that polkit refused the agent when it was registered by D-Bus name; now it is by process.*

## 2. Log and voltage

- [x] 2.1 Implement `escrituras.log`; verify success, NACK and unknown outcome.
- [x] 2.2 Require voltage before outputs; verify missing, matching and mismatching simulated values.
- [ ] 2.3 Document permissions in `docs/security.md`, including starting an agent under niri; verify the procedure on this PC. *Written. Starting an agent under niri needs Germán, on this PC.*
