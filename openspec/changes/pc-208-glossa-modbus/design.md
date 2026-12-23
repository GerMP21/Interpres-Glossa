# Design

## Context

The daemon enforces confirmation, function limits and suspension. The screen explains them.

## Goals / Non-Goals

**Goals:**

- A user can tell at any moment whether the tool is transmitting.

**Non-Goals:**

- Creating maps for each manufacturer.

## Decisions

### Persistent mode indicator

Shows "Listening" or "Reading: transmits" with text and icon.

### Repeated reading only by choice

The minimum interval is one second, and repetition stops when leaving the screen.

## Risks / Trade-offs

- [Register numbering varies between manuals] → Show protocol address and the 40001-style notation side by side.
