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

### Intervals from the adapter, date from the system

The clock of an adapter starts at any moment, so the first frame fixes the difference between both. Over hours they can drift apart by some milliseconds.

### Bounded statistics table

Standard identifiers fit in full; extended ones have a cap, and exceeding it is reported.

### Own candump writer

The format is small, so can-utils is not a runtime dependency. Arch does not package it: its reading of every kind of line was checked once in a Debian container, and a test keeps those lines fixed.

## Risks / Trade-offs

- [Disk slower than the bus] → Batches wait in memory, and what does not fit is counted as lost. If the disk is full the capture ends and says so.
