# glossa-live-log Specification

## Purpose
Displays high-rate live activity smoothly, with bounded memory and explicit indication of anything not shown.

## Requirements

### Requirement: Bounded memory

The log SHALL keep a configurable maximum number of rows and MUST state when older rows are no longer visible.

#### Scenario: Limit exceeded

- **WHEN** 200,000 records arrive with a limit of 50,000
- **THEN** the newest 50,000 remain, with at most a tenth more, and the view points to the session for the rest

### Requirement: Pause

Pausing the view MUST NOT stop reception or recording.

#### Scenario: Resume

- **WHEN** the user pauses for ten seconds and resumes
- **THEN** the view advances to the present and the session contains the whole interval

### Requirement: Stable scrolling

The view SHALL follow new data only when it is at the end.

#### Scenario: Reading old rows

- **WHEN** the user scrolls up while data arrives
- **THEN** the visible row does not move

### Requirement: Losses

The log MUST insert a visible mark where the channel reported losses.

#### Scenario: Lost records

- **WHEN** the channel reports 40 losses
- **THEN** a row shows the 40 lost records at that point

### Requirement: Smoothness

The view SHALL maintain at least 30 frames per second in the defined load test on the reference PC.

#### Scenario: Heavy CAN traffic

- **WHEN** the load test runs for one minute
- **THEN** the result reports frame rate and does not fall below 30 once the renderer has started
