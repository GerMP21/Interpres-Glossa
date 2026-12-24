# Design

## Context

`pc-303` leaves a reviewed driver with its patches, tested on x86_64 with clang. The phone's kernel is another version, for aarch64.

## Goals / Non-Goals

**Goals:**

- One source of the driver for the PC and the phone.

**Non-Goals:**

- New driver functions or official support from Nura.

## Decisions

### Inside the own kernel package if it is in use; otherwise, a package built against the kernel's sources

Both paths are in the PRD. The first one is simpler, and the second one is needed if Nura accepts the options.

### Same exact kernel version or no installation

The package depends on the exact version, so an update never leaves a module that cannot load.

## Risks / Trade-offs

- [The driver assumes x86_64] → Repeat the review of sizes and alignment before loading it.
