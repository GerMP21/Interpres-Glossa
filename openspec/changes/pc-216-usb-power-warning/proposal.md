# Proposal

## Why

SEG-20 is a P0 requirement that no change covered: the app must warn when the kernel reports overcurrent. A phone gives little current, and a short circuit on the bench looks like a bridge that fails for no reason.

## What Changes

- Detection of overcurrent on USB ports.
- Warning in Glossa and the CLI that names the port and the bridges that may be affected.
- A record in the session.

## Capabilities

### New Capabilities

- `usb-power-warning`: Tells the technician when the kernel reports a USB power problem that can explain a failure.

### Modified Capabilities

None.

## Impact

- Extends hotplug, capabilities and Home. It only reads sysfs and udev events, without new permissions.
- Depends on: pc-006, pc-008, pc-202
- PRD references: SEG-20, GUI-04
