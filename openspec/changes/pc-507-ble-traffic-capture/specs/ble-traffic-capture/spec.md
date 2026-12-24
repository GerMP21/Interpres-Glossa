# Spec Delta

## Purpose

Records the Bluetooth traffic of one chosen device in a standard format, without keys or data of other devices.

## ADDED Requirements

### Requirement: Explicit capture

The system SHALL capture only after the user chooses a device and starts it, with the `ble_capture` flag on, and MUST show that it is capturing.

#### Scenario: Flag off

- **WHEN** the user requests a capture with the flag off
- **THEN** it is rejected with the way to enable it and the helper does not start

### Requirement: Only the chosen device

The system MUST NOT save or deliver to any client traffic of other devices.

#### Scenario: Keyboard in use

- **WHEN** someone types on a Bluetooth keyboard during the capture of a sensor
- **THEN** the file has the sensor's traffic and nothing from the keyboard

### Requirement: No keys

The system MUST NOT save packets that carry pairing or encryption keys, and SHALL count what it discarded.

#### Scenario: Pairing during a capture

- **WHEN** the chosen device pairs during the capture
- **THEN** its keys are not in the file and the session says how many packets were left out

### Requirement: Separate privilege

The daemon MUST keep `CAP_NET_ADMIN` as its only capability. The helper MUST NOT run as root, transmit or have any capability other than `CAP_NET_RAW`.

#### Scenario: Inspect the processes

- **WHEN** the capabilities of both processes are read during a capture
- **THEN** each one has only its own

### Requirement: Standard file

The capture SHALL be saved in the session as btsnoop, with every loss counted.

#### Scenario: Open it elsewhere

- **WHEN** the file is opened with `btmon` or Wireshark
- **THEN** its packets appear in order and with their times
