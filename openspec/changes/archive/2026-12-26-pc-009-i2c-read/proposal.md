# Proposal

## Why

Scanning and reading a sensor is the most common use case and the first to cross every layer from the kernel to the CLI.

## What Changes

- I2C address scan.
- Register reads through SMBus and raw transfers.
- `i2c scan` and `i2c read` commands.

## Capabilities

### New Capabilities

- `i2c-read`: Finds I2C devices and reads their registers through USB bridges, returning exactly what the kernel reported.

### Modified Capabilities

None.

## Impact

- Adds the I2C engine and the `i2cdev` dependency.
- Depends on: pc-008
- PRD references: RF-10, CU-02
