# Spec Delta

## Purpose

Ensures Glossa can be used with a keyboard, screen reader, large text and different window sizes.

## ADDED Requirements

### Requirement: Keyboard

Every action SHALL be possible with the keyboard, with visible focus and a logical order.

#### Scenario: I2C read

- **WHEN** the user completes CU-02 without a pointer
- **THEN** every step can be reached and focus is always visible

### Requirement: Screen reader

Every control SHALL have a name, role and state, and important changes MUST be announced.

#### Scenario: Operation error

- **WHEN** a read fails
- **THEN** the screen reader announces the error and bus

### Requirement: No flooding

Live data MUST NOT generate an announcement per record.

#### Scenario: Heavy CAN traffic

- **WHEN** traffic runs with the screen reader active
- **THEN** only state changes and losses are announced

### Requirement: Large text

Glossa SHALL remain usable with text at 200 percent.

#### Scenario: Narrow window

- **WHEN** text is at 200 percent at 360 pixels
- **THEN** no action is cut off or unreachable

### Requirement: Not only color

Information MUST NOT depend only on color.

#### Scenario: High contrast

- **WHEN** the high-contrast theme is active
- **THEN** reading, writing, error and loss remain distinguishable
