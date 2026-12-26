# chip-profiles Specification

## Purpose
Translates registers of known chips into values with units, keeps the source bytes and avoids showing unverified data.

## Requirements

### Requirement: Identification

A profile MUST check the chip identifier before showing values.

#### Scenario: Different chip at 0x76

- **WHEN** the identifier belongs to a BMP280
- **THEN** it is reported as not being a BME280 and no humidity is shown

### Requirement: Values with source

The system SHALL show each value with its unit and the bytes used to calculate it.

#### Scenario: Temperature

- **WHEN** a BME280 is read with reference data
- **THEN** the temperature matches the datasheet calculation and its bytes are visible

### Requirement: Incomplete data

A profile MUST NOT show values if a required register is missing.

#### Scenario: Interrupted read

- **WHEN** the calibration read fails
- **THEN** the missing register is reported and no quantity is shown

### Requirement: Profile writes

Any register a profile needs to write MUST pass through write authorization.

#### Scenario: Sleeping sensor

- **WHEN** the BME280 is asleep and needs a mode change
- **THEN** the write is explained and authorized before it happens
