# adc-measurement Specification

## Purpose
Converts bridge analog readings into verifiable voltages and reports the reference used and any pin-function conflict.

## Requirements

### Requirement: Read in volts

The daemon SHALL report voltage, raw value, scale and reference for each reading.

#### Scenario: Battery reading

- **WHEN** a channel with a known scale is read
- **THEN** the voltage equals the raw value times the reported scale

### Requirement: Unknown reference

The daemon MUST NOT calculate volts if it does not know the scale.

#### Scenario: Missing scale

- **WHEN** the kernel does not expose a scale
- **THEN** only the raw value is returned with a missing-reference notice

#### Scenario: Ambiguous scale

- **WHEN** the MCP2221 driver reports the scale that it uses for two different references
- **THEN** only the raw value is returned, unless the user declares the reference

### Requirement: Range

The daemon SHALL mark readings at the end of the range as possibly saturated.

#### Scenario: Maximum value

- **WHEN** the channel returns the raw maximum
- **THEN** the result includes a saturation warning

### Requirement: Function conflict

The daemon MUST report when a pin is assigned to another function and MUST NOT change it silently.

#### Scenario: Pin in GPIO mode

- **WHEN** ADC is requested on a GPIO pin
- **THEN** the request is rejected with the current function
