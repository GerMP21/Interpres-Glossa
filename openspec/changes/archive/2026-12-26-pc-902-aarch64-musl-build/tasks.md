# Tasks

## 1. Cross-build

- [x] 1.1 Configure the target and sysroot; verify with `file` that daemon and CLI are aarch64 musl.
- [x] 1.2 Run the CLI and unit tests under QEMU user-mode emulation; verify they pass.

## 2. Alpine

- [x] 2.1 Create the Alpine edge container; verify daemon, CLI and test build with Alpine's Rust.
- [x] 2.2 Build Glossa in aarch64; verify it starts in a headless compositor. *`just glossa-arm`, 2026-12-25: compiled for Alpine and opened with QEMU in a headless weston.*

## 3. Handoff

- [x] 3.1 Write `docs/phone-handoff.md` with versions, dependencies, kernel options and pending items for `op6-402` and `op6-404`; verify each point against the PRD and the build results.
