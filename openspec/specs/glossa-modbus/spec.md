# glossa-modbus Specification

## Purpose
Presents Modbus RTU traffic and readings while clearly separating passive listening from requests that transmit on the bus.

## Requirements

### Requirement: Passive by default

The Modbus screen SHALL open in passive listening mode.

#### Scenario: First opening

- **WHEN** the user opens a Modbus port
- **THEN** listening starts and no byte is transmitted

### Requirement: Active reading identified

Glossa MUST label active reading as an operation that transmits and require its confirmation.

#### Scenario: Start reading

- **WHEN** the user chooses active reading
- **THEN** the transmission warning and prior listening appear before the first request

### Requirement: Other master

Glossa SHALL switch to passive listening when the daemon detects another master.

#### Scenario: Active PLC

- **WHEN** prior listening finds requests
- **THEN** the reason is shown and passive listening remains

### Requirement: Register table

Glossa SHALL show address, raw value, interpreted value, unit and reading time.

#### Scenario: Register without a map

- **WHEN** a register has no definition
- **THEN** the raw value appears without an invented unit

### Requirement: No writes

The screen MUST NOT offer register or coil writes.

#### Scenario: Tap a value

- **WHEN** the user taps a register
- **THEN** its detail opens and it cannot be edited
