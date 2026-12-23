# Design

## Context

The analyzer is used here with PulseView as an independent lab tool; its integration into Interpres arrives in `pc-306`. The network API does not exist yet, so PRU-21 cannot be fully closed.

## Goals / Non-Goals

**Goals:**

- Obtain evidence independent of the software being tested.

**Non-Goals:**

- Connecting to real machinery, which belongs to the field stage.

## Decisions

### Measure the adapter's transmit signal

Capture the TX line between controller and transceiver. The bus alone does not show which node produced the acknowledgment.

### Positive control

Repeat with an adapter in normal mode and confirm that the analyzer does see the acknowledgment. Without it, silence might be a wiring mistake.

### A failure blocks the milestone

No exceptions or waivers are recorded for safety tests.

## Risks / Trade-offs

- [The adapter has no accessible TX point] → Choose a model with a test point or use a two-node bus where the missing acknowledgment produces a visible error.
- [Bench RS-485 without isolation] → Use isolated adapters and a separate low-voltage supply.
