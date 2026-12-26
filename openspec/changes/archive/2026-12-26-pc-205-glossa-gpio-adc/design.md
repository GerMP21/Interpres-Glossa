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

Two buttons, low and high, instead of a switch, which would move before the confirmation. After each operation the lines are read again, so the screen only shows what the daemon reports.

### Pages with outputs stay open

Opening another bus does not close a page with active outputs, because closing it would release them without warning. A failure to release is shown and the notice stays.

### Changes come from readings

No known bridge announces edges, so watching a line reads it every 50 ms and says that shorter changes are lost.

### Periodic ADC reading only when visible

One reading per second, stopped when leaving. Avoids traffic with no viewer.

## Risks / Trade-offs

- [The user confuses a pin's number with the chip's leg] → Show both when the bridge is known.
