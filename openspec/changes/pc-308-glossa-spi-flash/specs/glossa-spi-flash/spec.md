# Spec Delta

## Purpose

Guides a technician through identifying and copying an SPI memory, and makes the reliability of the copy clear.

## ADDED Requirements

### Requirement: Preparation

Glossa MUST show voltage, wiring and target state before the first identification.

#### Scenario: Undeclared voltage

- **WHEN** the user tries to identify without declaring voltage
- **THEN** the step is blocked and the voltage requested

### Requirement: Identification

Glossa SHALL show the chip and capacity before allowing a dump.

#### Scenario: No response

- **WHEN** the chip does not respond
- **THEN** contact, orientation and voltage checks appear

### Requirement: Progress

Glossa SHALL show bytes, percentage and current stage, and allow cancellation.

#### Scenario: Screen off

- **WHEN** the phone turns off its screen during the dump
- **THEN** reading continues in the daemon and progress is correct on return

### Requirement: Result

Glossa MUST distinguish verified, unreliable and partial copies.

#### Scenario: Different readings

- **WHEN** the two readings do not match
- **THEN** the copy appears as unreliable and repeating is suggested

### Requirement: Read only

The memory screen MUST NOT offer erasing or programming.

#### Scenario: Identified chip

- **WHEN** the user views available actions
- **THEN** only identification, copy and export appear
