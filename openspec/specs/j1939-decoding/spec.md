# j1939-decoding Specification

## Purpose
Translates passive J1939 traffic into parameters and fault codes with units, marking anything incomplete or unknown.

## Requirements

### Requirement: Known parameters

The decoder SHALL show value, unit, PGN, SPN and source address for each known parameter.

#### Scenario: Engine speed

- **WHEN** PGN 61444 arrives with a valid SPN 190
- **THEN** revolutions per minute are shown with their source

### Requirement: Special values

The decoder MUST distinguish "not available" and "error" from a numeric value.

#### Scenario: Data not available

- **WHEN** the parameter bytes are 0xFFFF
- **THEN** "not available" is shown, without a number

### Requirement: Fault codes

The decoder SHALL show SPN, FMI, occurrence count and lamps of each DM1 message.

#### Scenario: Several faults

- **WHEN** a multipacket DM1 contains three faults
- **THEN** all three are shown after reassembly completes

### Requirement: Incomplete messages

The decoder MUST NOT show values from an incomplete message.

#### Scenario: Missing packet

- **WHEN** packet 2 of 4 is lost
- **THEN** the message is marked incomplete with its missing packet

### Requirement: User tables

The system SHALL load user tables and MUST show the source of each definition.

#### Scenario: Conflicting definition

- **WHEN** a user table redefines an SPN
- **THEN** the conflict is reported and the definition in use is identified
