# Proposal

## Why

With the module tested, Interpres can offer SPI, I2C, GPIO and UART from one bridge. It must remain experimental until bench evidence says otherwise.

## What Changes

- CH347T and CH347F recognition.
- All four interfaces grouped in one bridge.
- `ch347` flag, off by default.
- Detection of a missing module.

## Capabilities

### New Capabilities

- `ch347-bridge`: Offers the experimental interfaces of the CH347 as one bridge and makes missing drivers, limits and test status explicit.

### Modified Capabilities

None.

## Impact

- Extends the bridge table, udev rules and limits.
- Depends on: pc-303, pc-009, pc-012, pc-102
- PRD references: CH347T/F bridge; RF-10 to RF-13; `ch347` flag
