# Tasks

## 1. Interface

- [ ] 1.1 Implement mode query, configuration and confirmation; verify supported, missing and lost mode with recorded replies.
- [ ] 1.2 Implement refusal of incompatible interfaces; verify with recorded netlink replies that a release build rejects `vcan`; the kernel check is in `pc-900`.

## 2. Reception

- [ ] 2.1 Implement the receive-only wrapper; verify by test and code inspection that it exposes no write.
- [ ] 2.2 Connect reception to the live channel; verify standard, extended, remote and error frames with a fake source; the kernel check is in `pc-900`.

## 3. Client and safety

- [ ] 3.1 Add `can monitor`, the flag and the isolation reminder; verify it does not open with the flag off.
- [ ] 3.2 Automate the software parts of PRU-21 and PRU-22, and write `docs/protocols/can.md`; verify in Docker.
