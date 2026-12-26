# Proposal

## Why

Other programs should be able to read and write sessions without doubts, so the PRD asks for a published specification. It also lists metadata that `sesion.toml` does not have yet: without them, a session does not say with which equipment and settings it was made.

## What Changes

- `sesion.toml` gains the computer, API version, bridges, buses with their settings, flags, the client that opened it and whether anything was written.
- Specification of the format in `docs/session-format/`, under CC-BY-4.0.
- Sample sessions under CC0-1.0, including damaged and older ones.
- Format version 2, with version 1 still readable.

## Capabilities

### New Capabilities

- `session-format`: Describes each session completely and in a published format, so that anyone can interpret it later without Interpres.

### Modified Capabilities

None.

## Impact

- Changes the session writer, the reader in `interpres-common`, the report and `docs/sessions.md`.
- Depends on: pc-110, pc-210, pc-213
- PRD references: SES-04, SES-07, sesion.toml table; version 0.1 criterion
