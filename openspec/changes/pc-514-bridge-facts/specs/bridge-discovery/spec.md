# Spec Delta

## MODIFIED Requirements

### Requirement: Declared limits

The daemon SHALL report known bridge limits and MUST mark any speed without a bench measurement as `unmeasured`.

#### Scenario: MCP2221 without measurements

- **WHEN** an MCP2221 is queried
- **THEN** it reports I2C fixed at 400 kHz per the driver and effective speed `unmeasured`

#### Scenario: Limits that are not of I2C

- **WHEN** a serial cable, a CAN adapter or a bridge with shared pins is queried
- **THEN** it reports who controls the RS-485 direction, that CAN needs a confirmed listen-only mode, or that GPIO and ADC share pins

#### Scenario: Facts of each bridge

- **WHEN** a bridge with I2C, GPIO, ADC or a serial port is queried
- **THEN** it reports the voltages that it supports, the resolution of its ADC, whether it keeps the I2C bus before a read, whether it announces edges and whether it counts serial errors, and says "not known" for what no source confirms
