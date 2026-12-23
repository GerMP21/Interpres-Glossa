# Spec Delta

## Purpose

Lets local clients discover and use the Interpres daemon through a versioned contract, without touching hardware themselves.

## ADDED Requirements

### Requirement: Unprivileged execution

The daemon SHALL run as the `interpres` system user and MUST refuse to start as root.

#### Scenario: Started as root

- **WHEN** someone runs the daemon with uid 0
- **THEN** the process exits with an error naming the `interpres` user

### Requirement: Capabilities

The daemon SHALL report the API version, program version, available buses and the state of every flag.

#### Scenario: No bridges connected

- **WHEN** a client requests capabilities with no bridge attached
- **THEN** it receives an empty bus list plus versions and flags

### Requirement: Version compatibility

A client MUST refuse to operate with a daemon whose major API version differs from its own.

#### Scenario: Different major version

- **WHEN** the CLI uses API 1 and the daemon reports API 2
- **THEN** the CLI sends no operations and shows both versions

### Requirement: Flag configuration

The daemon SHALL use the default for each missing flag and MUST reject an invalid flags file.

#### Scenario: Unknown flag

- **WHEN** `flags.toml` contains a name that does not exist
- **THEN** the daemon does not start and names the flag and file

### Requirement: No outbound connections

The daemon MUST NOT open network connections the user did not request.

#### Scenario: Idle daemon

- **WHEN** the daemon has been running for one minute without requests
- **THEN** it has created no network connection
