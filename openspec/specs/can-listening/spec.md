# can-listening Specification

## Purpose
Receives traffic from a CAN bus without altering it, combining the controller's listen-only mode with software that cannot transmit.

## Requirements

### Requirement: Mandatory listen-only

The daemon MUST activate and confirm listen-only mode before bringing up a CAN interface.

#### Scenario: Mode confirmed

- **WHEN** a compatible adapter is opened at 250 kbit/s
- **THEN** the interface goes up only after the kernel reports listen-only as active

### Requirement: Incompatible adapter

The daemon MUST reject an adapter that does not announce listen-only mode.

#### Scenario: Mode not announced

- **WHEN** an adapter lacks that capability
- **THEN** it is not opened and the error explains the reason

### Requirement: No transmission

The product MUST NOT contain or expose an operation that transmits CAN frames.

#### Scenario: Transmission attempt

- **WHEN** a client calls an operation to send a frame
- **THEN** the API responds that it does not exist and there is no traffic

### Requirement: External reconfiguration

The daemon MUST stop using the interface if it loses listen-only mode.

#### Scenario: Another program changes the interface

- **WHEN** listen-only is disabled externally
- **THEN** the daemon closes the capture and records the event

### Requirement: Isolation reminder

The system SHALL remind the user of the isolation requirement before opening a machinery bus.

#### Scenario: First opening

- **WHEN** a client opens CAN for the first time in a session
- **THEN** the result shows the requirement for 12 V and 24 V equipment
