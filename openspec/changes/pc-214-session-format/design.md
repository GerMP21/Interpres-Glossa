# Design

## Context

Format 1 has identity, dates, state, counters and, once exported, the hash of each file. The rest can be partly deduced from `transacciones.jsonl`, but the serial number of a bridge or the active flags cannot.

## Goals / Non-Goals

**Goals:**

- A reader written only from the specification opens every sample.
- Nothing is invented for old sessions: what they do not say is shown as not recorded.

**Non-Goals:**

- Changing file names, converting old sessions or adding pcapng.

## Decisions

### Metadata is written as it becomes known

A bridge is added when it is first used, with the same atomic replacement that the file already has, so a crash does not lose it.

### Settings stay in the transactions, with a summary in the metadata

Each change of settings is already a record. The metadata lists the last ones of each bus, and the records decide if they differ.

### The computer is a model and a system, not a person

It stores model, kernel and architecture. The host name is left out because it often has the name of its owner.

### Version 2 only adds

Readers of version 1 already refuse later versions with a clear message.

## Risks / Trade-offs

- [Serial numbers identify equipment of the client] → The export notice already warns about them; the specification marks which fields can identify somebody.
