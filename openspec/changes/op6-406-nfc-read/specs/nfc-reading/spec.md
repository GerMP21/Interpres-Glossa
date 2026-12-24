# Spec Delta

## Purpose

Shows the type and readable data of an NFC tag through the kernel, without modifying it.

## ADDED Requirements

### Requirement: Identification

The system SHALL show the type and identifier of the tag, and say which data can be read.

#### Scenario: NDEF tag

- **WHEN** a tag with a public address is brought near
- **THEN** its type, identifier and address appear, and the address is not opened

### Requirement: Protected data

The system MUST NOT try keys, and SHALL show protected data as protected.

#### Scenario: Access card

- **WHEN** an access card with protected sectors is brought near
- **THEN** its type appears and its sectors are marked as protected

### Requirement: Read only

The system MUST NOT offer to write, format or emulate tags.

#### Scenario: Writable tag

- **WHEN** the tag accepts writing
- **THEN** it is shown as writable, without an action to write
