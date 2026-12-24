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

### Valid means that the memory still answers

A clip that moves reads `ff`, the same as an empty memory. After every 64 KB the engine asks for the JEDEC ID again, and stores the block only if it is the same.

### A partial copy is an answer

`Dump` returns the valid bytes and the reason, not an error, so that a client never loses what was read. It is one record in the session: its intent names the file before the first transfer, so a crash leaves a file that is known to be partial.

### What was not found in a document

JESD216 has another form of capacity for more than 256 MB. No document that was read defines it, so the capacity of such a memory must be declared. The known memories are the five whose datasheets were read; any other works through SFDP or `--capacity`.

## Risks / Trade-offs

- [The target processor is active] → Guide the user to hold it in reset or power it off, and compare readings.
- [Powering the board through the clip] → Warn about current and voltage; prefer the target's own supply when safe.
