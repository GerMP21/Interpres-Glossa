# session-recording Specification

## Purpose
Keeps a faithful record of every operation in open formats, including errors and data loss.

## Requirements

### Requirement: Automatic session

The daemon SHALL record every operation in a session and SHALL create a default one if none is open.

#### Scenario: First operation

- **WHEN** a client operates a bus with no open session
- **THEN** a session containing that operation is created

### Requirement: Transactions

Each operation SHALL be one JSON line with time and zone, bus, bridge, address when present, bytes and result.

#### Scenario: Failed read

- **WHEN** a read receives a NACK
- **THEN** the line contains the error and no read bytes

### Requirement: Lost data

The daemon MUST record the time and amount of lost data, or state that the amount is unknown.

#### Scenario: Bridge disconnected

- **WHEN** a bridge disconnects during a session
- **THEN** the session records it and remains readable

### Requirement: Recovery

An interrupted session SHALL remain readable up to its last complete record.

#### Scenario: Daemon crash

- **WHEN** the process dies while writing
- **THEN** after restart the session is marked interrupted and every complete line is kept

### Requirement: Storage failure

The daemon MUST NOT perform a bus write that it cannot record.

#### Scenario: Full disk

- **WHEN** there is no space and a write is requested
- **THEN** the operation is rejected before touching the bus
