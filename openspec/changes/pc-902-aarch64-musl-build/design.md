# Design

## Context

Only the x86_64 target is installed on this PC. The daemon uses `bluer`, which needs `libdbus`, so a fully static cross-build is not straightforward. Alpine uses dynamic linking.

## Goals / Non-Goals

**Goals:**

- Detect musl and architecture problems on each change.

**Non-Goals:**

- APKBUILDs, OpenRC, phone kernel or tests on the OnePlus 6, which are in `op6-401` to `op6-408`.

## Decisions

### Two separate checks

`cargo-zigbuild` gives a quick signal for the CLI and daemon; the Alpine container is the reference for packages.

### Sysroot with Alpine's `libdbus` for the cross-build

Preferred to disabling BLE, because the tested binary would be different.

### Glossa only in the aarch64 environment

GTK is not cross-compiled, as the research decided.

## Risks / Trade-offs

- [Emulation is too slow on this laptop] → Run Glossa on an arm64 runner when one is available. According to the PRD, GitHub offers them free only to public repositories, and this one is private; locally build only when its code or dependencies change.
- [`libsigrok` or `sigrok-cli` differ in Alpine] → Check availability and version in the container and record any difference.
