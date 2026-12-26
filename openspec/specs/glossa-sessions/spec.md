# glossa-sessions Specification

## Purpose
Lets users find, review and export recorded sessions without needing to know where they are stored.

## Requirements

### Requirement: Search

Glossa SHALL find sessions by date, bridge, bus and name.

#### Scenario: Search by bridge

- **WHEN** the user filters by CP2112
- **THEN** only sessions that used a CP2112 appear

### Requirement: Files as truth

The index MUST be rebuildable from the session files.

#### Scenario: Damaged index

- **WHEN** the index file is deleted or corrupted
- **THEN** it is rebuilt and all sessions reappear

### Requirement: Detail

Glossa SHALL show duration, bridges, writes, losses and whether the session was interrupted.

#### Scenario: Session with losses

- **WHEN** a session with lost data is opened
- **THEN** the loss is shown in the summary, not only in the log

### Requirement: Export

Glossa SHALL export to the location chosen by the user and show the verification result.

#### Scenario: Export finishes

- **WHEN** the user saves a session
- **THEN** the file is verified and its hash can be copied

### Requirement: Older versions

Glossa SHALL open sessions from previous format versions.

#### Scenario: Previous format

- **WHEN** a session with an earlier supported version is opened
- **THEN** it is shown without modifying its files

### Requirement: Share

Glossa SHALL let the user hand an exported session to another program, and MUST NOT send it anywhere by itself.

#### Scenario: Share with a client

- **WHEN** an export finished and was verified
- **THEN** the user can copy the file to paste it in another program, or open its folder

#### Scenario: Failed verification

- **WHEN** the exported file is not correct
- **THEN** no option to share it appears
