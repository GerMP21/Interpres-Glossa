# Proposal

## Why

The greatest risk of the project is not the code but the phone: without USB host and drivers, the OnePlus 6 cannot be the tool. The PRD asks to test it on the first day, while work on the PC continues.

## What Changes

- Unlock and installation of Nura.
- Tests of USB host with a powered USB-C hub, BLE and NFC, in that order.
- Reading of the current kernel version and configuration.
- A report that says whether the plan holds.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds `docs/phone/first-day.md` and its results. It changes no code. Needs the phone, an MCP2221 and a USB-C hub or dock with its own supply.
- Depends on: none in software; it can start when the phone arrives
- PRD references: PLT-03, PLT-05, SEG-20
