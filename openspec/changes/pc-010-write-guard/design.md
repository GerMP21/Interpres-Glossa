# Design

## Context

This PC runs niri and no graphical polkit agent was seen running. Authorizations retained by polkit last minutes, not a product session.

## Goals / Non-Goals

**Goals:**

- One point through which every write passes.

**Non-Goals:**

- Transmitting on machinery, which does not exist in the MVP.

## Decisions

### The daemon remembers the grant

Polkit authenticates and the daemon stores the grant for that client and session pair. Closing either one discards it.

### Text agent in the CLI

Without a graphical agent the CLI registers a terminal agent through `pkttyagent`. If none is available, the error explains why.

### A type proves authorization

Write functions require a value only the authorization point can create, so skipping it does not compile.

## Risks / Trade-offs

- [Another process under the same account can ask for permission] → Show the client and bus in the confirmation message.
- [Measuring voltage can change a pin's function] → Measure only if the bridge already has a channel configured for it.
