# Design

## Context

Drafted scripts in `tests/vm/` booted twice on this PC and returned an exit code. Two faults are known: `/sys` is mounted too late for `switch_root`, and the last script loads a program while the VM powers off. Germán asked on 2026-12-23 not to run VMs and to leave them for near the end.

## Goals / Non-Goals

**Goals:**

- No test loads modules into the PC's own kernel.
- A failure inside the VM is reported as a failure outside it, even if the VM hangs.

**Non-Goals:**

- Simulating electrical timing or replacing the hardware bench.

## Decisions

### Ask before the first run

Germán's instruction stands until he lifts it. If he prefers not to run VMs on this PC, the same scripts run only in CI.

### System kernel, small initramfs and shared files over 9p

Avoids maintaining a disk image and keeps the VM in a single process. The host's files are read-only and changes go to an overlay in memory.

### 1 GB and 2 CPUs by default

The PC is often short of memory. Environment variables can change both.

### Isolation tested without deleting anything

Create a uniquely named file inside the VM and check that it does not appear on the host.

### Buses that belong to no bridge, without weakening the daemon

The daemon refuses `i2c-stub`, `gpio-sim` and `vcan` because they hang from no USB bridge. An example program of the tests gives the same daemon a copy of sysfs that says that they do. Everything else is the real thing: drivers, service, polkit. The normal program is checked to refuse them.

### Programs of others are compiled, not installed

Arch packages neither `btvirt` nor `can-utils`. A stage of the Dockerfile compiles both from pinned sources, and they only run as separate programs.

### CI does not check the window of Glossa in the VM

Its image would need GTK and compile it again. `just vm-test` checks it on this PC, and a case that leaves something out says so.

## Found while applying

- **Losses before a silence were never reported.** The kernel attaches its counter to later messages, so CAN and UDP said "0 lost" after losing thousands at the end of a burst. Now the total is also asked for when nothing is left to read (`crates/interpres/src/losses.rs`).
- Without a session at the computer, reading also asks for a password, as `docs/security.md` says. The tests give that permission with a rule.
- The capture of Bluetooth traffic had never run under systemd. It works, with only `CAP_NET_RAW`.
- The modules of the CH347 load and unload in both installed kernels. This is part of `pc-303`, which still needs the bridge.

## Risks / Trade-offs

- [Kernel mistakes are discovered late] → Fix them in the engine that owns them and repeat its Docker tests. Earlier hardware bench runs may reveal them first.
- [`uhid` may not satisfy the MCP2221 driver] → Limit the spike to one day and leave raw transfers to the bench if it fails.
- [The CI runner offers no KVM] → Allow software emulation with a longer time limit.
