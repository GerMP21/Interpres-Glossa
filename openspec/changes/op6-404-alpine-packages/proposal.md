# Proposal

## Why

Everything that works on the PC must install on the phone as normal packages, with a service that starts by itself under systemd or OpenRC.

## What Changes

- APKBUILD files for the daemon, the CLI, Glossa and the CH347 module.
- OpenRC script next to the systemd unit.
- Own signed package repository.
- Udev rules reviewed for the phone's internal buses.

## Capabilities

### New Capabilities

- `phone-installation`: Installs Interpres and Glossa on a Nura phone with the same privileges and safety as on the PC.

### Modified Capabilities

None.

## Impact

- Adds `packaging/alpine/`. The programs do not change unless musl requires it.
- Depends on: pc-901, pc-902, op6-402, op6-403
- PRD references: PLT-11, PLT-12, PLT-13, PLT-14, SEG-01 to SEG-03, SEG-21
