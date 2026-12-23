# Design

## Context

`gpio-sim` can test levels and edges from `pc-900`; until then a fake chip is used. Edge support varies by driver and is checked when the line is opened.

## Goals / Non-Goals

**Goals:**

- No active output is left without an owner.

**Non-Goals:**

- PWM and bit-banging.

## Decisions

### Hold the line open in the daemon

The kernel does not guarantee the value after the descriptor closes. `gpio set` can hold it for a time or until interrupted.

### Explicit input before closing

Reconfigure the line, then release it. If the bridge is gone, record that the state is unknown.

### No known bridge announces edges

The MCP2221 driver has no interrupts. The CP2112 driver has them, but it produces them by reading the lines every few milliseconds, which this specification forbids presenting as edges. Both are rejected with the reason, and `gpio watch --every` reads periodically and says so. Delivering real edges waits for the first bridge that has them.

### Read every output back

The MCP2221 driver ignores a failure to set the value of a new output and reports success. The daemon reads the line afterwards and fails if it has the other value.

## Risks / Trade-offs

- [A killed daemon cannot return its outputs to input] → Document it. Outputs keep their state in the bridge, and no program can prevent it.

- [Returning to input can energize a load in some circuits] → Document the need for a resistor that defines the safe state.
- [The MCP2221 shares pins with its ADC] → Show the current function; `pc-013` handles joint configuration.
