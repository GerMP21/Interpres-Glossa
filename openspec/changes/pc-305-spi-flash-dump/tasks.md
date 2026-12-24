# Tasks

## 1. Engine

- [x] 1.1 Implement identification and SFDP; verify known, unknown, missing and malformed responses.
- [x] 1.2 Implement dump and double read; verify with the simulator below and above 16 MB.
- [x] 1.3 Implement progress, cancellation and partial files; verify interruption at several points.

## 2. Client

- [x] 2.1 Add `flash identify` and `flash dump`; verify hash and session.
- [ ] 2.2 Extend `docs/protocols/spi.md` with clip, voltage and target reset; verify the guide on the bench. (Written; not followed on the bench yet.)

## 3. Hardware

- [ ] 3.1 Read a test memory ten times; verify all ten hashes match the reference.
