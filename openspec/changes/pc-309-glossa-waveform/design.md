# Design

## Context

GTK 4.24 offers `snapshot()` and `GskPath`. The research recommends avoiding cairo because it does not reuse drawing nodes.

## Goals / Non-Goals

**Goals:**

- Cost proportional to screen width.

**Non-Goals:**

- Editing captures or displaying signals live during capture.

## Decisions

### Multilevel summary per channel

Store minimum, maximum and presence of edges by block. The visible zoom picks the level, so no pulse is lost.

### Build the summary outside the GTK thread

Show the available part and progress while it is built.

### Glossa receives the `.sr` by descriptor

It does not need permission to browse the session directory. It reads the file with the reader of `pc-307`.

## Risks / Trade-offs

- [The summary uses too much memory] → Limit it, store samples as bits and measure with the largest allowed capture.
