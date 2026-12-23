# Spec Delta

## Purpose

Provides touch screens for exploring BLE, observing WiFi and exchanging network messages.

## ADDED Requirements

### Requirement: BLE exploration

Glossa SHALL allow scanning, connecting, viewing services, reading and subscribing.

#### Scenario: Field station

- **WHEN** the user subscribes to a characteristic
- **THEN** new values appear with time and bytes

### Requirement: WiFi signal

Glossa SHALL show networks, channels and a selected network's signal over time.

#### Scenario: Move the antenna

- **WHEN** the user watches a network while moving
- **THEN** the series updates with its unit and data age

### Requirement: Network messages

Glossa SHALL show source, time and content of each UDP message and the state of each TCP connection.

#### Scenario: ESP32 board

- **WHEN** a board sends UDP to the selected port
- **THEN** its messages appear in text or hexadecimal

### Requirement: Radio state

Glossa MUST distinguish an empty result from a radio that is off, blocked or missing.

#### Scenario: Bluetooth blocked

- **WHEN** the radio is blocked
- **THEN** the state and action are shown instead of an empty list

### Requirement: Stop scanning

Glossa SHALL stop scanning when the user leaves the screen.

#### Scenario: Change screen

- **WHEN** the user leaves BLE during a scan
- **THEN** the scan started by Glossa ends
