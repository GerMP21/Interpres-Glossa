# Design

## Context

The table of identifiers has far fewer rows than the log, but they change constantly.

## Goals / Non-Goals

**Goals:**

- Useful for a mechanic and verifiable by an expert.

**Non-Goals:**

- Interpreting the cause of a fault or clearing codes.

## Decisions

### Three tabs: summary, faults and traffic

The summary shows known values; traffic keeps the raw data one step away.

### Refresh at most ten times per second

Values change faster than anyone can read. The log and session receive everything.

### Limited color highlighting

Mark recent changes with weight and an icon as well, for accessibility.

## Risks / Trade-offs

- [An absent fault is taken as proof that all is well] → Show "no faults observed" with capture time and losses.
