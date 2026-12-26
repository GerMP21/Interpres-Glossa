# Design

## Context

The table of identifiers has far fewer rows than the log, but they change constantly.

## Goals / Non-Goals

**Goals:**

- Useful for a mechanic and verifiable by an expert.

**Non-Goals:**

- Interpreting the cause of a fault or clearing codes.

## Decisions

### Four tabs: summary, faults, devices and traffic

The summary shows known values; traffic keeps the raw data one step away.

### Refresh at most ten times per second

Values change faster than anyone can read. The log and session receive everything.

### Limited color highlighting

Mark recent changes with weight and an icon as well, for accessibility.

### Decoding outside the interface

Records are understood in the thread that receives them. The interface reads the result, so a busy bus does not delay it. On 2026-12-23, with 10,000 frames per second and 200 identifiers, the reference laptop drew 38 of 40 updates in 4 s with the GPU and 35 without it, in a build without optimization.

### Words of the decoders are translated in one place

`names.rs` lists them, and a test fails if a decoder has a new one.

## Risks / Trade-offs

- [An absent fault is taken as proof that all is well] → Show "no faults observed" with capture time and losses.
