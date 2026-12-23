# Design

## Context

The daemon returns lines to input when the client disappears, which also covers a Glossa crash.

## Goals / Non-Goals

**Goals:**

- An output never stays active unnoticed.

**Non-Goals:**

- Automation, schedules or PWM.

## Decisions

### Confirm the level reported by the daemon

The switch changes only when the operation succeeds, so the screen does not claim an unapplied level.

### Periodic ADC reading only when visible

One reading per second, stopped when leaving. Avoids traffic with no viewer.

## Risks / Trade-offs

- [The user confuses a pin's number with the chip's leg] → Show both when the bridge is known.
