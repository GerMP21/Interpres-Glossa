# Tasks

## 1. Interface

- [x] 1.1 Implement mode query, configuration and confirmation; verify supported, missing and lost mode with a fake interface.
- [x] 1.2 Implement refusal of incompatible interfaces; verify that one that announces no modes, like `vcan`, is refused; the kernel check is in `pc-900`.

## 2. Reception

- [x] 2.1 Implement the receive-only wrapper; verify by test and code inspection that it exposes no write.
- [x] 2.2 Connect reception to the live channel; verify standard, extended, remote and error frames with a fake source; the kernel check is in `pc-900`.

## 3. Client and safety

- [x] 3.1 Add `can monitor`, the flag and the isolation reminder; verify it does not open with the flag off.
- [x] 3.2 Automate the software parts of PRU-21 and PRU-22, and write `docs/protocols/can.md`; verify in Docker.
