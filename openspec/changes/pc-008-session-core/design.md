# Design

## Context

No protocols exist yet, so tests use the simulated bus from `pc-007`. The file names come from the PRD and stay in Spanish as part of the decided format.

## Goals / Non-Goals

**Goals:**

- Files are the source of truth, with no database.

**Non-Goals:**

- Export, indexed search and CAN frame storage, which have their own changes.

## Decisions

### Two-phase records for operations that modify a bus

Record and sync the intent, operate, then record the result. A crash leaves `outcome unknown`.

### Sync reads in batches

Sync every second and on close. Syncing each read would slow fast buses.

### Wall clock plus monotonic clock

The first serves the report; the second gives intervals when the clock changes.

### Daemon-owned directory, no home access

Clients fetch data through the API, which allows `ProtectHome`.

## Risks / Trade-offs

- [Long sessions use a lot of disk] → Reject writes with less than 1 MiB free, and never delete sessions automatically. Showing the free space is left to `pc-209-glossa-sessions`.
