# Spec Delta

## Purpose

Identifies SPI flash memories and produces verifiable copies, without offering any operation that modifies their content.

## ADDED Requirements

### Requirement: Identification

The system SHALL show manufacturer, type and capacity of the JEDEC ID and MUST distinguish an unknown chip from no response.

#### Scenario: No clip contact

- **WHEN** the response is all 0xFF or 0x00
- **THEN** "no response" is reported with a wiring check, not a chip

### Requirement: Complete dump

The system SHALL read the complete capacity and save `memoria-N.bin` with its SHA-256 in the session.

#### Scenario: Known memory

- **WHEN** a memory with known content is read
- **THEN** file size and hash match the reference

### Requirement: Verification

The system SHALL read twice by default and MUST mark the dump as unreliable if the readings differ.

#### Scenario: Unstable contact

- **WHEN** one block differs between readings
- **THEN** it is marked unreliable with the address of the first difference

### Requirement: Interruption

A canceled or failed dump MUST be marked partial.

#### Scenario: Bridge disconnected

- **WHEN** reading fails at 40 percent
- **THEN** the file is marked partial with the number of valid bytes

### Requirement: Read only

The system MUST NOT offer operations to erase or program memory.

#### Scenario: Look for erase

- **WHEN** a client requests to erase the chip
- **THEN** the API responds that it does not exist
