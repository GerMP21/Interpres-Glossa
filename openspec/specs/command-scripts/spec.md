# command-scripts Specification

## Purpose
Saves and repeats bus operation sequences from any client, with the same safety and results as manual use.

## Requirements

### Requirement: Validation first

The system MUST validate the whole script before executing its first operation.

#### Scenario: Error on the last line

- **WHEN** line 20 has invalid syntax
- **THEN** the line is reported and no operation runs

### Requirement: Stop on failure

A script SHALL stop at the first error unless that line explicitly allows failure.

#### Scenario: Unexpected NACK

- **WHEN** the third operation fails
- **THEN** the remaining ones do not run and the failed line is reported

### Requirement: Writes announced

Before running, the system MUST state how many operations write and request normal authorization.

#### Scenario: Script with writes

- **WHEN** a script contains two writes
- **THEN** both are listed before authorization

### Requirement: Checks

A script SHALL be able to compare a response with an expected value.

#### Scenario: Different identifier

- **WHEN** 0x60 is expected and 0x58 is received
- **THEN** the script fails showing both values

### Requirement: Equivalent command

Glossa SHALL show the CLI command equivalent to each assembled operation.

#### Scenario: Copy command

- **WHEN** the user copies the command from an I2C read and runs it
- **THEN** the CLI performs the same operation
