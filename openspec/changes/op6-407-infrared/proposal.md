# Proposal

## Why

Recording and sending remote control codes is part of the MVP if the hardware allows it (P2). The OnePlus 6 apparently has no emitter, so it needs a USB transceiver, which also works on the PC.

## What Changes

- USB infrared receivers and emitters through `/dev/lirc`.
- Recording, names and sending of codes.
- `ir` commands and Glossa screen.

## Capabilities

### New Capabilities

- `infrared-codes`: Records and sends remote control codes through the kernel's infrared interface, only when the user asks.

### Modified Capabilities

None.

## Impact

- Adds the `ir` flag, off by default, an engine and udev rules for one known transceiver.
- Depends on: pc-010, pc-506, op6-402
- PRD references: RF-23 (P2), SEG-02, flag `ir`
