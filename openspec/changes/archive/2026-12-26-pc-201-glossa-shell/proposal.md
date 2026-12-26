# Proposal

## Why

Glossa is the main way to use the product. It needs an adaptive window, a reliable daemon connection and translation support before individual screens are added.

## What Changes

- GTK4 and libadwaita application that adapts from phone to laptop.
- Connection, reconnection and version mismatch states.
- Common error presentation with technical detail.
- Gettext, with English and Spanish.
- Renderer setting in the launcher.
- A common place for the settings of a bus: bottom sheet on the phone, side panel on the laptop.

## Capabilities

### New Capabilities

- `glossa-shell`: Provides the graphical application's adaptive frame, its connection to Interpres and consistent presentation of state and errors.

### Modified Capabilities

None.

## Impact

- Creates the UI in `crates/glossa`. Uses `gtk4` with `v4_24` and `libadwaita` with `v1_10`.
- Depends on: pc-008
- PRD references: GUI-01, GUI-02, GUI-04, GUI-07, GUI-09, API-04
