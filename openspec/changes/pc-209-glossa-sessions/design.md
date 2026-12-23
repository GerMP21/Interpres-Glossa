# Design

## Context

Files are the source of truth. The session directory belongs to the daemon.

## Goals / Non-Goals

**Goals:**

- Fast search over a thousand sessions.

**Non-Goals:**

- Automatic deletion, cloud sync or editing records.

## Decisions

### JSON index rebuilt from metadata

A thousand entries do not justify a database. Reconsider if measurement shows otherwise.

### File portal for export

It works in the sandbox and on the phone, and the daemon receives only the descriptor.

### User notes outside the original record

Name and notes go in their own metadata section with a date, without altering transactions.

## Risks / Trade-offs

- [The index falls behind the files] → Compare modification dates on startup and update only the changed ones.
