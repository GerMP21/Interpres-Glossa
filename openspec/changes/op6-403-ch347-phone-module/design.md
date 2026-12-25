# Design

## Context

`pc-303` leaves a reviewed driver with its patches, tested on x86_64 with clang. The phone's kernel is another version, for aarch64.

## Goals / Non-Goals

**Goals:**

- One source of the driver for the PC and the phone.

**Non-Goals:**

- New driver functions or official support from Nura.

## Decisions

### Inside our own kernel package, and nowhere else

The PRD had a second path: a package built against the sources of Nura's kernel. **It cannot work.** Since 2026-07-14 that kernel forces its lockdown in integrity mode, which refuses modules without the signature made during its own build. So the CH347 needs our kernel, also if Nura accepts the other options.

### Same exact kernel version or no installation

The package depends on the exact version, so an update never leaves a module that cannot load.

### Nothing in the driver depends on the processor

Reviewed on 2026-12-25, with our patches, and compiled for arm64 against 7.3.7 with clang and without compiler warnings. The unresolved symbols could not be checked, because the whole kernel was not built.

- **Sizes:** the only structure that goes through USB has 26 bytes and no padding, read from the arm64 module with `pahole`. The same as on the PC.
- **Alignment:** it and the lengths are copied with `memcpy` into the buffer, so nothing is read from an odd address.
- **Byte order:** the numbers go in the order of the processor. The chip expects the lowest byte first, and so does the kernel of the phone (`CONFIG_CPU_LITTLE_ENDIAN`). It would fail on a big-endian computer.
- **Memory for USB:** it comes from `usb_alloc_coherent`, which is right where the caches are not coherent.

Compiling does not prove that it works: 2.1 and 2.2 need the phone.

## Risks / Trade-offs

- [The driver was only written and tried on x86_64] → The review above, and a load on the phone before trusting any data.
