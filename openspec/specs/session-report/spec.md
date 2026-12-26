# session-report Specification

## Purpose
Produces a readable client report whose data can be traced back to the recorded session.

## Requirements

### Requirement: Summary

The report SHALL include date, equipment, bridges, configuration, operations, writes, errors and losses.

#### Scenario: Session with errors

- **WHEN** a report is generated from a session with failures
- **THEN** the failures appear in the summary

### Requirement: Traceability

Every measured value SHALL reference its record in the session, and the report SHALL include the session's hash.

#### Scenario: Review a value

- **WHEN** the client looks up a reported temperature
- **THEN** the reference leads to the original transaction

### Requirement: Technician's text separated

The report MUST distinguish recorded data from the technician's comments.

#### Scenario: Diagnosis

- **WHEN** the technician writes a conclusion
- **THEN** it appears under the technician's name and not as tool data

### Requirement: Self-contained file

The report MUST open without network access and MUST NOT load external resources.

#### Scenario: No connection

- **WHEN** the report is opened offline
- **THEN** it is complete

### Requirement: Content safety

Session data MUST be shown as text, never interpreted as code.

#### Scenario: Hostile UART text

- **WHEN** the session contains `<script>`
- **THEN** the literal text appears and nothing runs
