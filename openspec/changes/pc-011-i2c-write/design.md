# Design

## Context

A combined read already sends bytes to the device. This change covers bytes the user asks to write.

## Goals / Non-Goals

**Goals:**

- Raw transfers pass through the same authorization.

**Non-Goals:**

- Programming complete EEPROMs.

## Decisions

### Classify by requested content

A raw transfer with write messages is a write, except for the register selection made by the daemon's own read operation.

### Optional read-back

`--verify` is off by default because some registers change when read or are write-only.

## Risks / Trade-offs

- [An address does not prove a device is an EEPROM] → Present it as a possibility, not an identification.
