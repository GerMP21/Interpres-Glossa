# glossa-serial Specification

## Purpose
Provides a touch serial terminal with speed detection and faithful views of text and bytes.

## Requirements

### Requirement: Two views

Glossa SHALL switch between text and hexadecimal without losing data.

#### Scenario: Change view

- **WHEN** the user switches to hexadecimal during reception
- **THEN** the same bytes appear from the beginning of the visible buffer

### Requirement: Unsafe text

Terminal control sequences MUST NOT run actions in Glossa.

#### Scenario: Hostile sequence

- **WHEN** the target sends an escape sequence to change title or clipboard
- **THEN** it is shown as data and neither changes

### Requirement: Explicit transmission

Glossa SHALL show the line ending and bytes that will be sent.

#### Scenario: Send command

- **WHEN** the user types `help` with CRLF
- **THEN** the preview shows `68 65 6C 70 0D 0A` before sending

### Requirement: Detection

Glossa SHALL show candidates with their sample and let the user choose.

#### Scenario: Two candidates

- **WHEN** detection finds two plausible speeds
- **THEN** both appear and neither is applied without choosing

### Requirement: Time marks

Glossa SHALL show, when the user asks, the time at which each line of the terminal started to arrive, in both views.

#### Scenario: Turn on marks

- **WHEN** the user turns on the marks after a boot log arrived
- **THEN** the lines already received show their time too, and the bytes stay the same
