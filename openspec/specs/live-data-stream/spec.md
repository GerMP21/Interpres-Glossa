# live-data-stream Specification

## Purpose
Delivers high-rate live data to several clients and makes any loss visible, without letting a slow client affect the daemon.

## Requirements

### Requirement: Separate channel

The daemon SHALL deliver live data over a local descriptor obtained through the control API.

#### Scenario: Subscription

- **WHEN** a client subscribes to a bus
- **THEN** it receives a descriptor whose first message identifies format, version and bus

### Requirement: Visible loss

The channel MUST number records and report how many each client lost.

#### Scenario: Slow client

- **WHEN** a client stops reading during heavy traffic
- **THEN** on resuming it receives the exact number of records it did not get

### Requirement: Isolation

A slow client MUST NOT delay capture, session recording or other clients.

#### Scenario: Two clients

- **WHEN** one client stops and another reads normally
- **THEN** the second receives every record and the session is complete

### Requirement: Compatible format

A client MUST reject a stream with an unknown major version.

#### Scenario: Future version

- **WHEN** the first message announces a higher major version
- **THEN** the client closes the stream and shows both versions
