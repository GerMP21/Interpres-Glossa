# Proposal

## Why

Until here, protocol logic was tested with fake buses. Before packaging, the code must be checked against the kernel's real interfaces, which needs a disposable kernel of its own.

## What Changes

- Disposable QEMU/KVM VM with `vcan`, `vxcan`, `i2c-stub`, `gpio-sim` and `dummy_hcd`.
- `just vm-test`, which runs the tests inside it and returns their exit code.
- Every kernel check postponed from earlier changes.
- Time-boxed spike to emulate an MCP2221 through `uhid`, with a documented result.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Completes `tests/vm/`, whose first scripts were drafted on 2026-12-23, and extends CI. Uses the QEMU already installed.
- Depends on: pc-002, pc-015, pc-107, pc-205, pc-216, pc-501
- PRD references: PRU-03, PRU-06, RNF-11
