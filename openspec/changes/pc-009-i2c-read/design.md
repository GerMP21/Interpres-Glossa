# Design

## Context

`i2c-stub`, used from `pc-900`, supports only SMBus. The MCP2221 allows one message or a write plus read; the CP2112 reads up to 512 bytes and writes up to 61.

## Goals / Non-Goals

**Goals:**

- Use the mode the adapter declares instead of guessing.

**Non-Goals:**

- Writing data and 10-bit addresses.

## Decisions

### Choose by declared adapter functions

Query `I2C_FUNCS`; use `I2C_RDWR` if raw I2C is available and SMBus otherwise. The result states which was used.

### Mixed scan probing

Read one byte at 0x30-0x37 and 0x50-0x5F and use quick write elsewhere, as `i2cdetect` does, to lower the risk of altering memories.

### Register selection is not a data write

A combined read sends the register number but is classed as a read. The documentation says so.

### Open the node for each operation

The kernel's `i2c_del_adapter` waits until nobody has the node open. A daemon that kept it open would block the removal of an unplugged bridge.

### An empty scan on a CP2112 is inconclusive

Its driver reports silence and a stuck bus with the same error. If no address answers, the result says that both are possible instead of an empty list or a bus failure.

## Risks / Trade-offs

- [Some chips change state when read] → Document it and never repeat reads automatically.
- [Raw reads cannot be simulated] → Cover them with a fake adapter in tests and on the `pc-016` bench.
