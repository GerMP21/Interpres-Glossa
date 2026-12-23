# Proposal

## Why

The session is what Germán delivers to a client. It must travel as one file whose integrity can be checked without the tool.

## What Changes

- Compressed export with hashes.
- Integrity verification.
- Explicit choice about including serial numbers.
- `session export` and `session verify` commands.

## Capabilities

### New Capabilities

- `session-export`: Packages a session into one portable, verifiable file that can be opened with common tools.

### Modified Capabilities

None.

## Impact

- Extends sessions, API and CLI.
- Depends on: pc-105
- PRD references: SES-04, SES-07, CU-10
