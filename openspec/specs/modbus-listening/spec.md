# modbus-listening Specification

## Purpose
Interprets the traffic of an existing Modbus RTU network without transmitting, including requests, responses, errors and silences.

## Requirements

### Requirement: Passive listening

Listening MUST NOT transmit any byte on the bus.

#### Scenario: Full capture

- **WHEN** traffic is monitored for one minute
- **THEN** the serial port recorded zero bytes sent

### Requirement: Valid frames

The decoder MUST validate the CRC before showing fields and SHALL count invalid frames.

#### Scenario: Corrupted frame

- **WHEN** a frame arrives with an invalid CRC
- **THEN** it is counted as invalid and no registers are shown

### Requirement: Matching

The system SHALL relate each response to its request and report exceptions and missing responses.

#### Scenario: Device does not respond

- **WHEN** the master asks device 5 and no response is heard
- **THEN** "no response observed" is shown for device 5

### Requirement: Ambiguity

The system MUST mark a frame as ambiguous when it cannot tell a request from a response.

#### Scenario: Capture starts midway

- **WHEN** the first frame fits both forms
- **THEN** it is shown as ambiguous, without interpreted registers

### Requirement: Flag

Modbus functions SHALL be unavailable while `modbus_read` is off.

#### Scenario: Flag off

- **WHEN** a client starts listening
- **THEN** it is rejected with instructions for enabling it
