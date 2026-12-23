# Tasks

## 1. Interface

- [ ] 1.1 Implement mode query, configuration and confirmation; verify supported, missing and lost mode with recorded replies.
- [ ] 1.2 Implement refusal of incompatible interfaces; verify in the VM that a release build rejects `vcan`.

## 2. Reception

- [ ] 2.1 Implement the receive-only wrapper; verify by test and code inspection that it exposes no write.
- [ ] 2.2 Connect reception to the live channel; verify standard, extended, remote and error frames in the VM.

## 3. Client and safety

- [ ] 3.1 Add `can monitor`, the flag and the isolation reminder; verify it does not open with the flag off.
- [ ] 3.2 Automate the software parts of PRU-21 and PRU-22, and write `docs/protocols/can.md`; verify in the VM.
