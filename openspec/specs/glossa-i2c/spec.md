# glossa-i2c Specification

## Purpose
Lets a technician scan I2C, read registers and view known sensors with touch controls and a clear distinction for writes.

## Requirements

### Requirement: Address map

Glossa SHALL show each address as present, absent, error or not scanned.

#### Scenario: Partial scan

- **WHEN** the bus fails halfway
- **THEN** results obtained remain and the rest shows as not scanned

### Requirement: Distinct writes

Write actions MUST be distinguishable by text and icon, not only color.

#### Scenario: Grayscale

- **WHEN** the console is viewed without color
- **THEN** reading and writing remain distinguishable

### Requirement: Preview

Before writing, Glossa SHALL show address, register and exact bytes.

#### Scenario: Prepare write

- **WHEN** the user enters 0x27 for register 0xF4
- **THEN** those values are shown before confirming

### Requirement: Sensor values

Glossa SHALL show profile values with units and access to the source bytes.

#### Scenario: BME280

- **WHEN** the profile is applied to a BME280
- **THEN** temperature, humidity and pressure appear with their bytes one tap away

### Requirement: Invalid entry

Glossa MUST prevent sending an invalid value and explain the accepted format.

#### Scenario: Wrong address

- **WHEN** the user enters 0xA0
- **THEN** sending is disabled and a 7-bit address is requested

### Requirement: Console history

The console SHALL list what was done since the page was opened, with the time, the operation and its result or error, from the newest.

#### Scenario: Read after a failure

- **WHEN** a read fails and the next one succeeds
- **THEN** both are listed, the first with its error and the second with its bytes

#### Scenario: Repeat

- **WHEN** the user chooses an earlier operation
- **THEN** its values return to the fields and nothing is sent
