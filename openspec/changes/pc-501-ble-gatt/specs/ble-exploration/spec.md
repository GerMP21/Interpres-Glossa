# Spec Delta

## Purpose

Discovers BLE devices and reads their GATT data through BlueZ while recording what was observed.

## ADDED Requirements

### Requirement: Scan

The system SHALL show each device's address, address type, name if present, signal and last-seen time.

#### Scenario: Device without a name

- **WHEN** a device does not publish a name
- **THEN** it appears by address with the name marked as unknown

### Requirement: GATT listing

The system SHALL list services and characteristics with their UUID and permitted operations.

#### Scenario: Known service

- **WHEN** the device offers the battery service
- **THEN** its standard name and UUID appear

### Requirement: Read and subscribe

The system SHALL read characteristics and deliver notifications with their time and original bytes.

#### Scenario: Subscription

- **WHEN** a subscribed characteristic notifies three times
- **THEN** the three notifications appear in order and in the session

### Requirement: No writes

The MVP MUST NOT offer characteristic writes, except the descriptor the system uses to subscribe.

#### Scenario: Writable characteristic

- **WHEN** a characteristic allows writing
- **THEN** it is shown as writable, without an action to write

### Requirement: Radio state

The system MUST distinguish a missing, powered-off and blocked radio, and MUST NOT turn it on without a request.

#### Scenario: Bluetooth off

- **WHEN** the user scans with the radio off
- **THEN** the state and the way to turn it on are shown
