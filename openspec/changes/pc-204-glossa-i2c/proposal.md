# Proposal

## Why

Scanning and reading a sensor from the app is the flow that shows the product's value. This completes CU-02 without a terminal.

## What Changes

- Address map.
- Console with address, register, bytes and reading.
- Chip profiles with values and source bytes.
- Common console component that separates reading from writing.
- History of the console with each operation and its decoded answer.

## Capabilities

### New Capabilities

- `glossa-i2c`: Lets a technician scan I2C, read registers and view known sensors with touch controls and a clear distinction for writes.

### Modified Capabilities

None.

## Impact

- Adds the I2C screen and a console component reused by later screens.
- Depends on: pc-015, pc-202, pc-203
- PRD references: GUI-03, CU-02, screens 3 and 4
