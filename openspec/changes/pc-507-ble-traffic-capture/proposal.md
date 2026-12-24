# Proposal

## Why

When a BLE device disconnects or answers badly, reading its data does not say why. The traffic between the computer and its radio does. Germán decided on 2026-12-23 to include its capture, which the PRD had left to be confirmed.

## What Changes

- Capture of the traffic of one chosen BLE device, saved as btsnoop in the session.
- Separate helper program with the one privilege that the kernel asks for, so the daemon gains none.
- Removal of other devices' traffic and of pairing keys before anything is saved.
- `ble capture` command and button in Glossa.
- `ble_capture` flag, off by default.

## Capabilities

### New Capabilities

- `ble-traffic-capture`: Records the Bluetooth traffic of one chosen device in a standard format, without keys or data of other devices.

### Modified Capabilities

None.

## Impact

- Adds a small program, its systemd service and one file per capture in the session. The daemon keeps `CAP_NET_ADMIN` as its only capability.
- Depends on: pc-501, pc-506, pc-214
- PRD references: RF-19, CU-08, SES-04
