# Proposal

## Why

Interpres is the sole owner of the buses and every client depends on its API. The process, its system identity and its version contract must exist before any bus is added.

## What Changes

- `interpres` daemon on the system bus, with its own user and no root.
- Capabilities method with API version, program version, buses and flags.
- `/etc/interpres/flags.toml` support.
- Shared client library that rejects a different major version.
- One D-Bus object per bus, next to the one of the daemon.

## Capabilities

### New Capabilities

- `daemon-control-api`: Lets local clients discover and use the Interpres daemon through a versioned contract, without touching hardware themselves.

### Modified Capabilities

None.

## Impact

- Creates `crates/interpres`, `crates/interpres-api`, and the systemd unit, sysusers entry and D-Bus policy in `packaging/`.
- Depends on: pc-001, pc-002
- PRD references: API-01, API-03, API-04, SEG-01, RNF-11, RNF-22
