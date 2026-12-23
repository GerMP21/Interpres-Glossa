# Proposal

## Why

Configuring a sensor requires register writes. With authorization in place, writing can be added without creating a way around it.

## What Changes

- Register writes and raw transfers.
- Extra confirmation at typical EEPROM addresses.
- `i2c write` command.

## Capabilities

### New Capabilities

- `i2c-write`: Writes to I2C devices with authorization, bridge limits and warnings before operations that could alter memories.

### Modified Capabilities

None.

## Impact

- Extends the I2C engine and CLI.
- Depends on: pc-009, pc-010
- PRD references: RF-10, SEG-15
