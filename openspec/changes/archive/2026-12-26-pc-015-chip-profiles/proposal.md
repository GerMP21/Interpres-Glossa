# Proposal

## Why

A technician needs a temperature, not eight bytes. Profiles translate known registers into values with units while keeping the original data.

## What Changes

- Profile format for I2C chips.
- BME280 profile with compensation.
- `i2c profile` command.

## Capabilities

### New Capabilities

- `chip-profiles`: Translates registers of known chips into values with units, keeps the source bytes and avoids showing unverified data.

### Modified Capabilities

None.

## Impact

- Adds profiles to `interpres-proto` and their use in the CLI.
- Depends on: pc-011
- PRD references: RF-33, RF-32, CU-02
