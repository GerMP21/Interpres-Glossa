# session-export Specification

## Purpose
Packages a session into one portable, verifiable file that can be opened with common tools.

## Requirements

### Requirement: Single file

The system SHALL export a closed session as one compressed file with all its content.

#### Scenario: Export with CAN

- **WHEN** a session with transactions and CAN is exported
- **THEN** the file contains `sesion.toml`, `transacciones.jsonl`, `can0.log` and `escrituras.log` if there were writes

### Requirement: Verification

`sesion.toml` SHALL list the hash of every other file, and the system MUST detect changed, missing or extra files.

#### Scenario: Changed file

- **WHEN** one byte of `can0.log` changes
- **THEN** verification fails and names that file

### Requirement: Open access

The export SHALL be readable without Interpres.

#### Scenario: Another computer

- **WHEN** the file is extracted with standard tools
- **THEN** the text files and CAN log open with their usual tools

### Requirement: Safe import

The system MUST reject paths outside the destination, links and sizes above the limit.

#### Scenario: Malicious file

- **WHEN** the package contains `../outside`
- **THEN** it is rejected without writing outside the destination

### Requirement: Sensitive data

Before exporting, the system SHALL say that a session may contain firmware, keys and serial numbers.

#### Scenario: Console capture

- **WHEN** a UART session is exported
- **THEN** the notice appears and the original content is not altered
