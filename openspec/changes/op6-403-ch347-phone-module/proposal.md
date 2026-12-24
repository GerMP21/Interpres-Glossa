# Proposal

## Why

The CH347 is the MVP's only SPI bridge and has no driver in the official kernel. On the phone, DKMS does not exist and akms does not work, because Nura's kernel does not publish its headers.

## What Changes

- Package of the CH347 module for the phone's kernel.
- Rebuild rule for each kernel version.
- Load, disconnect and loop tests on the phone.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Reuses the sources of `kernel/ch347/` without copying them.
- Depends on: pc-303, op6-402
- PRD references: CH347T/F bridge; Platforms, CH347 module
