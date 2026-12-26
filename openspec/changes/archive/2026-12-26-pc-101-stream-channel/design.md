# Design

## Context

Session recording and client delivery have different guarantees. Only the first is the record of the work.

## Goals / Non-Goals

**Goals:**

- Bounded memory use with any number of slow clients.

**Non-Goals:**

- Network transport, which arrives in `pc-504`.

## Decisions

### Sequenced-packet Unix socket

It preserves message boundaries and detects closure. A pipe was rejected because it needs manual resynchronization.

### One bounded queue per client

When full, discard the oldest records and count them, so the view stays close to real time.

### Session before clients

The recorder consumes from the source on its own path and never shares the client queue.

## Risks / Trade-offs

- [The binary format becomes hard to change] → Include version and length in each record and allow unknown record types to be skipped.
