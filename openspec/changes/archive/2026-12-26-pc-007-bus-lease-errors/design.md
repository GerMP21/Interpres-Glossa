# Design

## Context

Kernel I2C and SPI calls block and cannot be cancelled from Rust.

## Goals / Non-Goals

**Goals:**

- A stuck bus costs at most one thread.

**Non-Goals:**

- Electrically recovering a stuck I2C bus.

## Decisions

### One thread per open bus

It serializes by construction. A `spawn_blocking` task per operation was rejected because hangs could exhaust the pool.

### `degraded` state after a timeout

The kernel call is still running, so the bus accepts nothing more until it returns or the bridge is removed. A late result is logged, never delivered as success.

### Each bridge says how it reports silence

The MCP2221 driver returns `ENXIO` when no device answers. The CP2112 driver returns `ETIMEDOUT` for silence and for a stuck bus alike. The bridge table records both cases, and the error never claims to tell them apart when the driver does not.

### Tie the lease to the D-Bus connection

The bus is released when the client's name vanishes, with no custom heartbeat.

### Changes are found by comparing

After each request that can alter a bus, and once per second, the daemon compares the state of every bus with the last one announced. No path can forget to announce, not even a kernel call that returns late.

## Risks / Trade-offs

- [A write may have completed even though it timed out] → The error says the outcome is unknown and the daemon does not retry.
