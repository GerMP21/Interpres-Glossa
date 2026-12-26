# Proposal

## Why

When a tractor and implement do not understand each other, the first question is who is on the bus and who stopped responding. This covers EJ-04 without transmitting.

## What Changes

- List of nodes from address claims and traffic.
- Decoded ISOBUS names.
- Requests without an observed response.
- `isobus nodes` command.

## Capabilities

### New Capabilities

- `isobus-observation`: Identifies the devices heard on an ISOBUS network and highlights silences or unanswered requests without intervening.

### Modified Capabilities

None.

## Impact

- Extends `interpres-proto` and the CLI.
- Depends on: pc-106
- PRD references: RF-18, EJ-04
