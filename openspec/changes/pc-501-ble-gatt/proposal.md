# Proposal

## Why

Field stations and sensors often publish data over BLE. The Bluetooth radio in this PC allows CU-08 to be developed before the phone arrives.

## What Changes

- Scan with name, address, signal and services.
- GATT connection, service listing, reads and subscriptions.
- `ble scan`, `ble inspect`, `ble read` and `ble watch` commands.
- BLE records in `transacciones.jsonl`.

## Capabilities

### New Capabilities

- `ble-exploration`: Discovers BLE devices and reads their GATT data through BlueZ while recording what was observed.

### Modified Capabilities

None.

## Impact

- Adds `bluer` and its C dependency `libdbus`. Uses the system's BlueZ service.
- Depends on: pc-008, pc-101, pc-214
- PRD references: RF-19, CU-08, `ble` flag
