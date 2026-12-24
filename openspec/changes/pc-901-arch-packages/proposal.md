# Proposal

## Why

Until now everything runs from the source tree. A technician needs to install, update and remove the product with pacman, with a hardened service from the first start.

## What Changes

- Packages for the daemon, CLI, Glossa and CH347 module.
- Hardened systemd unit.
- Clean installation, upgrade and removal.
- Tests in a clean Arch VM.

## Capabilities

### New Capabilities

- `system-installation`: Installs, upgrades and removes Interpres predictably on Arch and CachyOS, with minimum privileges and without losing sessions.

### Modified Capabilities

None.

## Impact

- Completes `packaging/arch/`. Fixes the D-Bus and executable names.
- Depends on: pc-900, pc-212, pc-213 to pc-216, pc-304, pc-307, pc-309, pc-506, pc-507
- PRD references: RNF-20, RNF-22, PLT-13, SEG-01, SEG-03
