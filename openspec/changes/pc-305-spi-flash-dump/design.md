# Design

## Context

Memories larger than 16 MB need 4-byte addressing. In-circuit, the target's processor can compete for the memory.

## Goals / Non-Goals

**Goals:**

- Ten identical reads of the test memory.

**Non-Goals:**

- Writing flash, NAND, QSPI or extracting firmware from inside a processor.

## Decisions

### Own read engine

It needs only JEDEC, SFDP, status and read commands. flashrom was rejected because it can write and would open the hardware outside the daemon. Its chip table is GPL, so ours is written from the datasheets.

### Fixed operations without per-transfer authorization

The engine sends only known read commands. It requires a declared voltage and one confirmation because it powers signals toward a circuit.

### SFDP first, table second

The JEDEC ID does not always encode capacity. If neither gives it, the user must declare it.

### 4-byte commands without changing mode

Use the dedicated read command when SFDP announces it, to avoid leaving the memory in another mode.

## Risks / Trade-offs

- [The target processor is active] → Guide the user to hold it in reset or power it off, and compare readings.
- [Powering the board through the clip] → Warn about current and voltage; prefer the target's own supply when safe.
