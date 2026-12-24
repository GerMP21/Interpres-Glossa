# Proposal

## Why

Nura's kernel for the OnePlus 6 lacks CAN, `gs_usb`, MCP2221, CP2112 and other drivers. Without them the phone does not see the MVP's bridges. Germán decided to propose them to Nura and to keep his own package as a backup.

## What Changes

- Configuration fragment with the missing options.
- Merge request text that explains the use case.
- Own kernel package built with pmbootstrap, as a backup.
- Proposal of a hardware tools category in Nura's configuration check.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds `kernel/oneplus6/` with the fragment under GPL-2.0-only. Needs `pmbootstrap` and space on disk.
- Depends on: op6-401
- PRD references: PLT-01, PLT-02, PLT-04
