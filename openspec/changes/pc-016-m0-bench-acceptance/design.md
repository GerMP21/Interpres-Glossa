# Design

## Context

No bridge was connected to the PC at planning time. This change cannot be completed until the hardware is available.

## Goals / Non-Goals

**Goals:**

- Another person can repeat the bench with the same connections.

**Non-Goals:**

- Publishing speeds or running a thousand transactions per bridge, which belongs to `pc-903`.

## Decisions

### Guided tests with automatic checks

The program asks for each connection and checks the result through the CLI. Human inspection is limited to the relay and multimeter.

### Versioned result files

Record date, kernel, bridge, version and result. Keep failures instead of replacing them with a later success.

## Risks / Trade-offs

- [Connecting a relay directly to a pin] → Require a transistor, diode and suitable supply in the diagram before starting.
- [A counterfeit or faulty bridge] → Record its serial and USB descriptor, and repeat with another unit before blaming the software.
