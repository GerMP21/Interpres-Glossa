# Design

## Context

This PC has an accessible `/dev/kvm` and every listed module in kernel 7.3.9. `i2c-stub` answers only SMBus commands and `vcan` has no listen-only mode.

## Goals / Non-Goals

**Goals:**

- No test loads modules into the PC's own kernel.
- A failure inside the VM is reported as a failure outside it, even if the VM hangs.

**Non-Goals:**

- Simulating electrical timing or replacing the hardware bench.

## Decisions

### System kernel, custom initramfs and read-only root

Avoids maintaining a disk image. A full Arch image was rejected because of its size and upkeep.

### 1 GB and 2 CPUs by default

The PC is often short of memory. Environment variables can raise both.

### GitHub Actions as the initial proposal

GitHub is already authenticated here and the PRD cites arm64 runners for public repositories. The repo stays unpublished until the trademark search is done, so `just check` and `just vm-test` must be sufficient locally.

## Risks / Trade-offs

- [`uhid` may not satisfy the MCP2221 driver] → Limit the spike to one day; if it fails, document it and leave raw transfers to the bench.
- [The CI runner offers no KVM] → Allow software emulation with a longer time limit.
