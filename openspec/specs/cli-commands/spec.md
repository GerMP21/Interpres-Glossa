# cli-commands Specification

## Purpose
Lets users and scripts operate Interpres from a terminal with readable results, stable JSON output and predictable exit codes.

## Requirements

### Requirement: Exit codes

The CLI SHALL return 0 on success and distinct documented codes for bus, permission, usage and daemon connection errors.

#### Scenario: Daemon stopped

- **WHEN** `status` runs without a daemon
- **THEN** the CLI exits with the connection code and explains how to start the service

#### Scenario: Invalid argument

- **WHEN** a nonexistent command is run
- **THEN** the CLI exits with the usage code without contacting the daemon

### Requirement: JSON output

With `--json` the CLI SHALL write only valid JSON, including its schema version, to standard output.

#### Scenario: Error in JSON mode

- **WHEN** an operation fails with `--json`
- **THEN** standard output holds a JSON object with code, bus, message and suggested action

### Requirement: Access only through the daemon

The CLI MUST NOT open hardware devices directly.

#### Scenario: User can read a node

- **WHEN** the user can read a `/dev` node but the daemon is stopped
- **THEN** the CLI fails without opening the node
