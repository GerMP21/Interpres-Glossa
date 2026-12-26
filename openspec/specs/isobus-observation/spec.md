# isobus-observation Specification

## Purpose
Identifies the devices heard on an ISOBUS network and highlights silences or unanswered requests without intervening.

## Requirements

### Requirement: Observed nodes

The system SHALL list each observed address with its name if known, last activity and message count.

#### Scenario: Capture started late

- **WHEN** a node transmits but its claim was not seen
- **THEN** its address is listed with an unknown name

### Requirement: Address changes

The system SHALL keep the history when a name changes address.

#### Scenario: Address conflict

- **WHEN** two names claim the same address
- **THEN** both and the order of claims are shown

### Requirement: Unanswered requests

The system SHALL show requests with no response observed within the configured time.

#### Scenario: Implement does not respond

- **WHEN** a terminal makes a request and nothing is heard
- **THEN** it is shown as "no response observed", without claiming a fault

### Requirement: Passive observation

The system MUST NOT request names or claim an address.

#### Scenario: Unknown name

- **WHEN** a node never announced its name
- **THEN** it stays unknown and nothing is sent
