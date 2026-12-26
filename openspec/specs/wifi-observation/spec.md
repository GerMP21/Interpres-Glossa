# wifi-observation Specification

## Purpose
Shows nearby WiFi networks and signal quality at a location without changing the current connection.

## Requirements

### Requirement: Status

The system SHALL show interface, connected network, channel, band and signal.

#### Scenario: Not connected

- **WHEN** the interface has no network
- **THEN** it shows as disconnected and scanning remains possible

### Requirement: Scan

The system SHALL list each access point with its last-seen time.

#### Scenario: Repeated name

- **WHEN** two access points share a name
- **THEN** they appear separately by BSSID

### Requirement: Connection unchanged

Scanning MUST NOT change network, profiles or radio state.

#### Scenario: Scan while connected

- **WHEN** the user scans while connected
- **THEN** the same connection remains active when finished

### Requirement: Honest units

The system MUST state whether the signal is a percentage or dBm and MUST NOT convert one into the other as if it were a measurement.

#### Scenario: Only percentage available

- **WHEN** the service provides only a percentage
- **THEN** it is shown as a percentage

### Requirement: Tracking

The system SHALL record signal readings with their time during tracking.

#### Scenario: Move the antenna

- **WHEN** the user tracks a network for one minute
- **THEN** the session contains the series of readings
