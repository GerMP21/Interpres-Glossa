# Design

## Context

USB adapters do not expose edge timing, so detection must reopen or reconfigure the port at each speed and assess the data.

## Goals / Non-Goals

**Goals:**

- Prefer an undecided result to a wrong one.

**Non-Goals:**

- Measuring arbitrary speeds; the logic analyzer serves that purpose.

## Decisions

### Bounded list of speeds

Start with 115200, 9600, 57600, 38400, 19200, 230400, 460800 and 921600. The user can supply another list.

### Combined score

Use readable text, repetition and framing errors when available. Text alone would fail with binary protocols.

## Risks / Trade-offs

- [Traffic is brief or occurs only at boot] → Say so and let the user restart the target while detection waits.
