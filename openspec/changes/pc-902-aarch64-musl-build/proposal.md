# Proposal

## Why

The product's main target is a phone with aarch64 and musl. Checking the build now from the PC avoids discovering incompatibilities when the OnePlus 6 arrives.

## What Changes

- Cross-compilation of the daemon and CLI to aarch64 musl.
- Build and tests in an Alpine edge container.
- Glossa build in an emulated or native aarch64 environment.
- Phone handoff document.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Extends CI and `packaging/`. Needs `cargo-zigbuild`, the Rust target and QEMU user-mode emulation, which runs single programs and is not a VM.
- Depends on: pc-506, pc-309
- PRD references: PLT-10, PLT-11, PLT-12, PRU-04
