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

### Tie the lease to the D-Bus connection

The bus is released when the client's name vanishes, with no custom heartbeat.

## Risks / Trade-offs

- [A write may have completed even though it timed out] → The error says the outcome is unknown and the daemon does not retry.
