# Spec Delta

## Purpose

Installs Interpres and Glossa on a Nura phone with the same privileges and safety as on the PC.

## ADDED Requirements

### Requirement: Installation

The packages SHALL install the daemon, its user, permissions and service without manual changes.

#### Scenario: First start

- **WHEN** the packages are installed on a clean Nura image and the service starts
- **THEN** the CLI shows the capabilities without errors

### Requirement: Both init systems

The service SHALL start, restart after a failure and stop under systemd and OpenRC.

#### Scenario: Failure under OpenRC

- **WHEN** the daemon dies unexpectedly
- **THEN** it starts again and the session can be read up to its last record

### Requirement: Internal buses

The daemon MUST NOT have access to any internal bus of the phone.

#### Scenario: Power chip

- **WHEN** the daemon's user tries to reach each internal I2C, SPI and GPIO node
- **THEN** the system denies permission before any of them is opened

### Requirement: Safe defaults

`can_listen`, `modbus_read`, `ch347`, `net_api`, `ble_capture`, `nfc` and `ir` MUST be off after installing.

#### Scenario: New installation

- **WHEN** the flags are read after installing
- **THEN** all seven are off
