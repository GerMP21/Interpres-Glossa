# Design

## Context

The API already delivers bridge limits, flags and signals.

## Goals / Non-Goals

**Goals:**

- Reach a bus in at most three taps from Home.

**Non-Goals:**

- Operating a bus.

## Decisions

### Model fed by daemon signals

Request the full state on connecting and apply later changes. If a signal is lost, reload the whole state.

### Bridge as a group, bus as an action

Avoids showing `/dev` nodes as if they were separate devices.

## Risks / Trade-offs

- [Too many warnings hide the important one] → Show one warning per bridge by severity and keep the rest in its detail.
