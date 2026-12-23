# Design

## Context

USB adapters do not expose edge timing, so detection must reconfigure the port at each speed and assess the data. The port stays open, since opening it pulses DTR and RTS and can restart the device.

## Goals / Non-Goals

**Goals:**

- Prefer an undecided result to a wrong one.

**Non-Goals:**

- Measuring arbitrary speeds; the logic analyzer serves that purpose.

## Decisions

### Bounded list of speeds

Start with 115200, 9600, 57600, 38400, 19200, 230400, 460800 and 921600. The user can supply another list.

### Short rounds

Listen half a second at each speed and repeat until a speed stands out or the time ends. Each step is an operation of the session, so a client that leaves stops the search and the evidence is kept.

### Seven bits with parity

Many scales use 7E1. Received as 8N1, every byte has the same parity, so it can be recognized and proposed.

### Combined score

Use readable text, repetition and framing errors when available. Text alone would fail with binary protocols.

## Risks / Trade-offs

- [Traffic is brief or occurs only at boot] → Say so and let the user restart the target while detection waits.
