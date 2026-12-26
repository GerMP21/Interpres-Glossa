# Proposal

## Why

Live traffic is useful only if it can be kept and compared. Recording in candump format lets the client open it without Interpres.

## What Changes

- `can0.log` recording in candump format.
- Filters and per-identifier statistics.
- Loss counters and timestamp source.
- `can stats` command.

## Capabilities

### New Capabilities

- `can-recording`: Records CAN traffic in an open format and summarizes activity by identifier, keeping timestamps and losses explicit.

### Modified Capabilities

None.

## Impact

- Extends sessions, the CAN engine and the CLI.
- Depends on: pc-104
- PRD references: RF-17, SES-02, RNF-03, CU-06
