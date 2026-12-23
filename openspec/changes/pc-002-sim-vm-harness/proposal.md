# Proposal

## Why

CAN, I2C and GPIO tests need kernel modules and root. Doing that on the work PC is risky and hosted runners may not allow it; a disposable VM solves both.

## What Changes

- Disposable QEMU/KVM VM with `vcan`, `vxcan`, `i2c-stub`, `gpio-sim` and `dummy_hcd`.
- A command that runs integration tests inside it and returns their exit code.
- CI definition that uses the same commands as the PC.
- Time-boxed spike to emulate an MCP2221 through `uhid`, with a documented result.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds `tests/vm/` and CI configuration. Uses the QEMU and virtiofsd already installed.
- Depends on: pc-001
- PRD references: PRU-02, PRU-03
