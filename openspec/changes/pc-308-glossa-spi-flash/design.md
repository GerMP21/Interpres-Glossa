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

Going back does not end the copy: the page stays, and the same bus shows it again. Opening something else drops the page and its lease, so the daemon ends the copy and keeps what arrived. The page says so before the copy starts.

### The result takes the focus

On a phone the result is below the steps. The focus goes to it, which scrolls there and lets a screen reader say it. The SHA-256 is shown without the hyphens that GTK adds between lines, because somebody can copy it by hand.

### Time estimate only from observed progress

No estimate is shown until there is enough data.

## Risks / Trade-offs

- [The clip slips midway] → Double reading detects it; the result offers to repeat without losing the session.
