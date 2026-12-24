# Design

## Context

It is not decided which machine will be used or with whose permission. J1939's complete table is paid, so many messages of the manufacturer will have no name.

## Goals / Non-Goals

**Goals:**

- Every frame is counted as decoded, unknown or incomplete, and none disappears.

**Non-Goals:**

- Transmitting, reverse engineering a brand or diagnosing the machine.

## Decisions

### "Decoded completely" means accounted for

Public messages show their values, and the rest keeps its identifier and bytes. No name or value is guessed.

### Listen with the engine off first

Then on and still, and moving only if somebody else drives.

### Recordings can identify a machine and its owner

They can have serial numbers and positions. They are published as samples only with permission and after removing that data.

## Risks / Trade-offs

- [The machine fails near the test and the tool is blamed] → Record the state before connecting, use an accepted adapter and have written permission.
