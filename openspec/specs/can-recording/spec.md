# can-recording Specification

## Purpose
Records CAN traffic in an open format and summarizes activity by identifier, keeping timestamps and losses explicit.

## Requirements

### Requirement: Open recording

Every received CAN frame SHALL be saved in a format that can-utils can read.

#### Scenario: Replay

- **WHEN** a recording is replayed on `vcan` with can-utils
- **THEN** identifiers, data and order match

### Requirement: Filters do not discard

View filters MUST NOT remove frames from the recording.

#### Scenario: Active filter

- **WHEN** the client shows only one identifier
- **THEN** the session keeps every received frame

### Requirement: Statistics

The daemon SHALL report count, period and last data for each identifier.

#### Scenario: Silent module

- **WHEN** a periodic identifier stops appearing
- **THEN** its time since last reception keeps growing and it remains listed

### Requirement: Losses

The daemon MUST count kernel-reported losses and MUST NOT present an incomplete capture as complete.

#### Scenario: Full buffer

- **WHEN** the kernel reports 12 discarded frames
- **THEN** statistics and session show 12 lost frames

### Requirement: Timestamp source

The session SHALL state whether timestamps come from the adapter or the system.

#### Scenario: Adapter without timestamps

- **WHEN** the adapter provides no hardware time
- **THEN** the session marks them as system timestamps
