# Design

## Context

Only the x86_64 target is installed on this PC. The daemon needs no C library besides the one of the system, since `pc-501` uses `zbus` instead of `bluer` and its `libdbus`. Alpine uses dynamic linking.

## Goals / Non-Goals

**Goals:**

- Detect musl and architecture problems on each change.

**Non-Goals:**

- APKBUILDs, OpenRC, phone kernel or tests on the OnePlus 6, which are in `op6-401` to `op6-408`.

## Decisions

### Two separate checks

`cargo-zigbuild` gives a quick signal for the CLI and daemon; the Alpine container is the reference for packages.

### Glossa only in the aarch64 environment

GTK is not cross-compiled, as the research decided.

## Risks / Trade-offs

- [Emulation is too slow on this laptop] → Run Glossa on an arm64 runner when one is available. According to the PRD, GitHub offers them free only to public repositories, and this one is private; locally build only when its code or dependencies change.
- [`libsigrok` or `sigrok-cli` differ in Alpine] → Check availability and version in the container and record any difference.

## Found while applying

- The three programs are static. `qemu-aarch64-static` ran the 139 unit tests of the decoders, the common crate, the client and the capture helper, and started the CLI.
- **The tests that start another program do not run emulated**, among them those of the daemon and the CLI: that needs QEMU registered in the kernel, which every container of this computer shares. `tests/docker/check-alpine` runs them with Alpine's musl, on x86_64.
- **2.2 stays open.** Compiling Glossa for aarch64 under emulation needs QEMU registered in the kernel of this computer, or an arm64 runner, which GitHub gives free only to public repositories.
- What Alpine found: the measuring tool of `pc-903` did not compile, the published format did not define `kernel_queue_full`, and a remote viewer delayed local programs (see `pc-504`). The three are corrected.
