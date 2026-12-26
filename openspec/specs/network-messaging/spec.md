# network-messaging Specification

## Purpose
Listens to and exchanges UDP and TCP messages chosen by the user, preserving their source, order and original bytes.

## Requirements

### Requirement: UDP listener

The system SHALL show source, time and bytes of each datagram, without joining datagrams.

#### Scenario: Two datagrams

- **WHEN** a board sends two consecutive datagrams
- **THEN** two messages appear with their source

### Requirement: TCP connection

The system SHALL show when the connection opens, closes or fails, and MUST NOT present TCP blocks as separate messages.

#### Scenario: Remote close

- **WHEN** the other end closes
- **THEN** the closure is recorded and distinguished from an error

### Requirement: Explicit destination

The system MUST connect or send only to the address and port entered by the user.

#### Scenario: Send

- **WHEN** an authorized client sends to an address
- **THEN** exactly those bytes go to that destination and are recorded

### Requirement: Listening scope

The listener MUST state the interface on which it opens and SHALL use a specific one when chosen.

#### Scenario: All interfaces

- **WHEN** the user listens without choosing an interface
- **THEN** the result says which addresses are exposed

### Requirement: Privileged ports

The daemon MUST NOT gain privileges to open ports below 1024.

#### Scenario: Port 502

- **WHEN** the user listens on port 502
- **THEN** the operating system's error and a suggestion for another port are shown
