# Proposal

## Why

A technician's first step is to plug in a cable and see what it offers. This is also where each bridge's limits are stated, so the tool never promises what the hardware cannot do.

## What Changes

- Udev hotplug detection for the MVP bridges.
- Identity, buses and known limits of each bridge.
- Connect and disconnect signals for all clients.
- `bridges` and `watch` CLI commands.

## Capabilities

### New Capabilities

- `bridge-discovery`: Reports which USB bridges are connected, which buses they offer and their limits, and notifies clients when anything changes.

### Modified Capabilities

None.

## Impact

- Extends API capabilities and adds D-Bus signals.
- Depends on: pc-004, pc-005
- PRD references: RF-01, RF-02, CU-01, quality bar
