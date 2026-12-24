# Proposal

## Why

Reading what a card or tag says is part of the MVP if the phone allows it (P2). The OnePlus 6 has an NXP chip that the kernel can handle once its driver is on.

## What Changes

- Detection of the NFC chip.
- Type of tag and readable data.
- `nfc read` command and Glossa screen.

## Capabilities

### New Capabilities

- `nfc-reading`: Shows the type and readable data of an NFC tag through the kernel, without modifying it.

### Modified Capabilities

None.

## Impact

- Adds the `nfc` flag, off by default, and an engine.
- Depends on: op6-401, op6-402, pc-506; it is skipped if `op6-401` finds no chip that works
- PRD references: RF-22 (P2), flag `nfc`
