# Proposal

## Why

The PRD lists a settings screen (screen 13) that no change covered. Without it, a technician does not know which functions are off or how to turn them on without reading files.

## What Changes

- Settings screen with flags, usual voltage and renderer.
- Explanation of what each flag enables, its risk and how to change it.
- Versions of Glossa, Interpres and the API, with the licenses.

## Capabilities

### New Capabilities

- `glossa-settings`: Shows how Interpres is configured and keeps the user's preferences without weakening any safety rule.

### Modified Capabilities

None.

## Impact

- Adds one screen and Glossa's own preferences file. The daemon does not change.
- Depends on: pc-201, pc-202, pc-010
- PRD references: screen 13, GUI-07, API-03, RNF-21
