# Design

## Context

The candump format cannot store losses or timestamp source; those go in session metadata. can-utils was not found by that name in the configured repositories.

## Goals / Non-Goals

**Goals:**

- Recording fidelity over display speed.

**Non-Goals:**

- Decoding frame meaning.

## Decisions

### Save before filtering

Filters apply in client delivery. Kernel filters are not used because they would hide traffic from the record.

### Bounded statistics table

Standard identifiers fit in full; extended ones have a cap, and exceeding it is reported.

### Own candump writer

The format is small and tested against can-utils in Docker, so can-utils is not a runtime dependency.

## Risks / Trade-offs

- [Disk slower than the bus] → Large write buffer, measured losses and a warning before exhaustion.
