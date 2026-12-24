# Design

## Context

A listen-only node cannot ask who is present. It knows only what it heard since the capture began.

## Goals / Non-Goals

**Goals:**

- Separate observation from diagnosis.

**Non-Goals:**

- Virtual terminal, task controller or implement control.

## Decisions

### State derived from recorded frames

The same code processes live traffic and files, so a finding can be reproduced later.

### Cautious language

Use "not observed" instead of "missing" or "broken", because the capture may have started late or lost frames.

### Names from published documents

The layout of the 64 bits comes from the introduction to J1939 that Kvaser publishes, and the names of the most common functions from the public list of isobus.net. Until 2026-12-23 both came from the source code of `AgIsoStack++`, which the PRD does not allow for decoders; every value was checked again and none changed. The rest of functions and all the manufacturers are shown by number.

## Risks / Trade-offs

- [Lost frames create false silences] → Show losses next to any unanswered request.
