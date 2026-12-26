# logic-decoding Specification

## Purpose
Decodes protocols from a logic capture and links every message and error to the samples that support it.

## Requirements

### Requirement: Decoding

The system SHALL decode I2C, SPI and UART with channels and parameters chosen by the user.

#### Scenario: I2C capture

- **WHEN** a capture contains a read from 0x76
- **THEN** address, direction, bytes and acknowledgments appear

### Requirement: Position

Each annotation SHALL include the first and last sample it covers.

#### Scenario: Locate error

- **WHEN** an address receives no acknowledgment
- **THEN** the annotation points to that bit's interval

### Requirement: Insufficient sampling

The system MUST warn when the sample rate is insufficient for the signal.

#### Scenario: Undersampled SPI

- **WHEN** the clock is close to half the sample rate
- **THEN** the result carries a reliability warning

### Requirement: Incomplete data

The system MUST mark a message cut off at the start or end of the capture as incomplete.

#### Scenario: Capture starts late

- **WHEN** the capture begins in the middle of a byte
- **THEN** that byte is not shown as complete

### Requirement: Independent of sigrok

Decoding MUST work without sigrok installed.

#### Scenario: Session from another computer

- **WHEN** a saved capture is decoded on a computer without sigrok
- **THEN** the result is the same as where it was captured

### Requirement: Original intact

Decoding MUST NOT modify the `.sr` file.

#### Scenario: Repeat with other settings

- **WHEN** the same capture is decoded twice
- **THEN** its hash does not change
