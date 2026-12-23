# Design

## Context

The operation belongs to the daemon and continues without a visible window, but its lease depends on the client staying connected.

## Goals / Non-Goals

**Goals:**

- Complete CU-03 with one hand.

**Non-Goals:**

- Viewing or analyzing firmware content.

## Decisions

### Step flow for memories, console for free SPI

The common case is guided; free transfers use the shared console.

### Keep the client alive during the dump

Ask the system not to suspend and explain that closing Glossa cancels the operation.

### Time estimate only from observed progress

No estimate is shown until there is enough data.

## Risks / Trade-offs

- [The clip slips midway] → Double reading detects it; the result offers to repeat without losing the session.
