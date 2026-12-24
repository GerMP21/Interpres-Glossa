# Spec Delta

## Purpose

Records and sends remote control codes through the kernel's infrared interface, only when the user asks.

## ADDED Requirements

### Requirement: Recording

The system SHALL save the times of a code and mark an incomplete one.

#### Scenario: Button cut short

- **WHEN** the signal ends before a complete code
- **THEN** it is saved as incomplete and cannot be sent

### Requirement: Sending

Each sending MUST be requested, authorized and recorded, and MUST NOT be repeated automatically.

#### Scenario: Send once

- **WHEN** the user sends a recorded code
- **THEN** it is sent once and appears in `escrituras.log`

### Requirement: Equipment

The system SHALL distinguish a receiver, an emitter and both.

#### Scenario: Only receiver

- **WHEN** the device cannot send
- **THEN** sending is not offered and the reason is shown
