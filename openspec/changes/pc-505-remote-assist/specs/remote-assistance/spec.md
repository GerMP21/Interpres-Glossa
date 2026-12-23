# Spec Delta

## Purpose

Lets an expert follow a technician's capture remotely while the technician keeps full control of the equipment.

## ADDED Requirements

### Requirement: Pairing

The technician SHALL be able to share a code containing address, token and certificate fingerprint.

#### Scenario: Valid code

- **WHEN** the expert enters the code
- **THEN** the client connects after checking the fingerprint

#### Scenario: Different fingerprint

- **WHEN** the server presents another certificate
- **THEN** the client refuses the connection and explains it

### Requirement: Remote view

The expert SHALL see buses, live traffic and the active session.

#### Scenario: CAN capture

- **WHEN** the technician listens to CAN and the expert is connected
- **THEN** the expert sees the same decoded values

### Requirement: Visible origin

Clients MUST always show whether they are viewing a remote device.

#### Scenario: Switch device

- **WHEN** Glossa goes from local to remote
- **THEN** the device name and "read only" remain visible

### Requirement: No remote control

Remote clients MUST NOT show actions that operate the equipment.

#### Scenario: I2C console

- **WHEN** the expert opens a remote I2C bus
- **THEN** they see its history, without transmission or lease controls

### Requirement: Interrupted connection

On reconnecting, the client MUST show the interval it did not receive.

#### Scenario: Network drop

- **WHEN** the network drops for thirty seconds
- **THEN** the view resumes and marks the interval or lost records
