# Proposal

## Why

J1939 frames are unreadable without translation. Showing revolutions, temperature and fault codes is the core value of CU-06.

## What Changes

- PGN, source and destination decoding.
- Common public SPNs and DM1 fault codes.
- Passive reassembly of multipacket messages.
- User-supplied tables.
- `j1939 monitor` command.

## Capabilities

### New Capabilities

- `j1939-decoding`: Translates passive J1939 traffic into parameters and fault codes with units, marking anything incomplete or unknown.

### Modified Capabilities

None.

## Impact

- Adds a decoder to `interpres-proto`, tables and a CLI command.
- Depends on: pc-105
- PRD references: RF-18, RF-32, CU-06
