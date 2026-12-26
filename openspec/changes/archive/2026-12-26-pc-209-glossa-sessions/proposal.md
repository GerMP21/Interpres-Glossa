# Proposal

## Why

Finding last week's job and handing it to the client should not require browsing directories. This completes CU-10 in Glossa.

## What Changes

- Searchable session list.
- Detail with operations, writes and losses.
- Export with verification.
- Rebuildable local index.
- Sharing an exported session.

## Capabilities

### New Capabilities

- `glossa-sessions`: Lets users find, review and export recorded sessions without needing to know where they are stored.

### Modified Capabilities

None.

## Impact

- Adds a session index to the daemon and screens to Glossa.
- Depends on: pc-110, pc-201
- PRD references: SES-05, SES-07, CU-10, screen 11
