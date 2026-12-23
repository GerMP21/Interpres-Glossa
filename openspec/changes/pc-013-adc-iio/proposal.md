# Proposal

## Why

Measuring a battery or analog sensor completes CU-05. The MCP2221 uses the same pins for GPIO and ADC, so the tool must expose that limitation.

## What Changes

- Reads of the three ADC channels through IIO.
- Volts reported with the raw value and reference.
- MCP2221 pin-function detection.
- `adc read` command.

## Capabilities

### New Capabilities

- `adc-measurement`: Converts bridge analog readings into verifiable voltages and reports the reference used and any pin-function conflict.

### Modified Capabilities

None.

## Impact

- Adds an IIO reader and a documented option for `hid-mcp2221`.
- Depends on: pc-012
- PRD references: RF-14, CU-05
