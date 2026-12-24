# Design

## Context

The running kernel is 7.3.9 built with clang and ThinLTO, and LTS 6.18.68 is also installed. Both have headers. The LTS kernel was built with GCC, so each one needs its own compiler. Kernel module signing is enabled but not enforced in the configuration that was read.

## Goals / Non-Goals

**Goals:**

- Reproducible build from a pinned commit.
- Failures are isolated from the work PC.

**Non-Goals:**

- Integrating the bridge into the daemon or submitting the driver to the official kernel.

## Decisions

### Pinned copy with separate patches

Keeps the origin and makes updates reviewable. A submodule was rejected because the build would depend on a third-party server.

### Build with `LLVM=1` when the kernel used clang

The DKMS configuration detects it from the target kernel's configuration, not the running one.

### Reviewed before the first load

The review found that the original never activates CS, returns one I2C byte too many, starts GPIO outputs with the wrong level and can write out of its memory. Six patches correct it. `kernel/ch347/README.md` lists them, with what only the bridge can answer.

### First load in a VM with USB passthrough

This step waits for Germán's go-ahead to run VMs, and `pc-304` waits for it. Docker does not help: the module would run in the PC's own kernel. A kernel failure does not take down the work PC. Loading on the PC comes after disconnect tests.

### Kernel code never moves to Interpres

It preserves the boundary between GPL-2.0-only and GPL-3.0-or-later. This driver keeps its GPL-2.0-only license. A new driver of our own could be GPL-2.0-only OR MIT, and tables needed on both sides would be MIT.

## Risks / Trade-offs

- [Little-tested driver] → Review sizes, locks and disconnection before loading; keep the feature experimental and off.
- [A kernel update breaks the build] → Test every installed kernel and document how to remove the module.
- [The license is not clear in every file] → Confirm it before copying; if unclear, stop and contact the author.
