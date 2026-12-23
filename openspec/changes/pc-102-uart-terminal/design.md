# Design

## Context

Opening a tty can toggle DTR and RTS, which resets some boards. A pseudoterminal does not reproduce electrical errors or those lines.

## Goals / Non-Goals

**Goals:**

- Reception without modifying the bytes.

**Non-Goals:**

- Automatic speed detection and RS-485 direction control.

## Decisions

### Raw mode without echo or conversion

Line discipline must not change data. Text conversion happens only in the client.

### Declare the DTR and RTS policy

Keep them inactive as soon as the port opens and warn that a pulse at opening may be unavoidable with some drivers.

### The user declares the electrical level

A USB adapter's identifier does not prove whether its output is TTL or RS-232. Ask before enabling transmission.

## Risks / Trade-offs

- [Connecting RS-232 to a TTL port damages the target] → Show the declared level and wiring before enabling transmission.
