# Proposal

## Why

The CH347 has no SPI or I2C driver in the official kernel. The external module must be reviewed, built with CachyOS's clang kernel and tested before Interpres depends on it.

## What Changes

- Reviewed and pinned copy of the `aystarik/ch347_vcp` driver.
- DKMS package for this PC's kernels.
- Load, unload, disconnect and loop tests.
- Patch list and upstream contact plan.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds `kernel/ch347/` under GPL-2.0-only and DKMS files. Needs `dkms` and a CH347T or CH347F.
- Depends on: pc-001, pc-301
- PRD references: CH347T/F bridge; Licenses; Platforms, CH347 module
