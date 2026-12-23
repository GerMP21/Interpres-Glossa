# Proposal

## Why

The kernel on this PC already includes `spi-ch341`. It offers a way to validate SPI with a maintained driver while the CH347 matures. It is optional: the PRD leaves it as an open question.

## What Changes

- CH341A recognized as an SPI bridge.
- Binding to `spidev` without root in the daemon.
- Declared limits and voltage warning.
- Loop and flash test on hardware.

## Capabilities

### New Capabilities

- `ch341a-spi-bridge`: Offers SPI through the CH341A using the official kernel driver, with its limits and voltage risk made explicit.

### Modified Capabilities

None.

## Impact

- Extends the bridge table, udev rules and packaging. No external kernel module.
- Depends on: pc-301
- PRD references: RF-11; open topic "Add the CH341A"
