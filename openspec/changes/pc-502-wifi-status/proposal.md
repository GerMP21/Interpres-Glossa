# Proposal

## Why

When a station loses its connection, the technician needs to see which networks and signal reach that spot. NetworkManager is already active on this PC and provides that data. The daemon needs no capability for it, only a polkit rule to ask for scans.

## What Changes

- Interface state and current connection.
- Network scan with channel, band, signal and security.
- Signal tracking over time.
- `wifi status`, `wifi scan` and `wifi watch` commands.

## Capabilities

### New Capabilities

- `wifi-observation`: Shows nearby WiFi networks and signal quality at a location without changing the current connection.

### Modified Capabilities

None.

## Impact

- Adds a NetworkManager D-Bus client and a polkit rule in `packaging/`.
- Depends on: pc-008, pc-101
- PRD references: RF-20, CU-09
