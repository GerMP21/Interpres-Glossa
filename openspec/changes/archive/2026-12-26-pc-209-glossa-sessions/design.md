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

### Library shared by the programs

The format of the sessions and the check of a package are in `interpres-api`, so Glossa verifies what it exported with the same code as `session verify`.

### Records in parts

The API returns up to 500 records at a time, all of them or only the writes or the problems. A session can have hours of traffic.

### Previous versions

There is only one version of the format. The test uses a session without the fields that were added later.

### Sharing with the clipboard and the folder

Screen 11 asks to share. The desktop portals have no general sharing function, so Glossa puts the file on the clipboard, which file managers and mail or chat programs accept, and opens its folder. Glossa opens no connection.

## Risks / Trade-offs

- [The index falls behind the files] → Compare modification dates on startup and update only the changed ones.
