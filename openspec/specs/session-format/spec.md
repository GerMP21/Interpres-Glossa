# session-format Specification

## Purpose
Describes each session completely and in a published format, so that anyone can interpret it later without Interpres.

## Requirements

### Requirement: Complete description

The system SHALL record in `sesion.toml` the computer, the versions of Interpres and its API, each bridge used with its manufacturer, product and serial number, each bus with its settings, the flags, the client that opened the session and whether there were writes.

#### Scenario: Session with one bridge

- **WHEN** a session reads a sensor through an MCP2221 and is closed
- **THEN** `sesion.toml` names the bridge, its serial number, the I2C bus and its speed, and says that there were no writes

### Requirement: Unknown is not empty

The system MUST distinguish a value that the equipment does not provide from one that was not recorded.

#### Scenario: Bridge without a serial number

- **WHEN** a bridge has no serial number
- **THEN** the metadata says that it has none

### Requirement: Older sessions

Interpres SHALL open sessions of format 1 and MUST NOT change them.

#### Scenario: Open format 1

- **WHEN** the user opens a session made before this change
- **THEN** it is shown completely and the new fields appear as not recorded

### Requirement: Published specification

The specification SHALL define every file, field, unit and version, and a test MUST fail if the program writes a field that it does not define.

#### Scenario: New field

- **WHEN** a developer adds a field without documenting it
- **THEN** `just check` fails and names the field
