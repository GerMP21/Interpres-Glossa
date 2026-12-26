# daemon-control-api Specification

## Purpose
Lets local clients discover and use the Interpres daemon through a versioned contract, without touching hardware themselves.

## Requirements

### Requirement: Unprivileged execution

The daemon SHALL run as the `interpres` system user and MUST refuse to start as root.

#### Scenario: Started as root

- **WHEN** someone runs the daemon with uid 0
- **THEN** the process exits with an error naming the `interpres` user

### Requirement: Capabilities

The daemon SHALL report the API version, program version, the state of every flag, and each connected bridge with its buses, its limits, the state of each bus and the voltage declared for it.

#### Scenario: No bridges connected

- **WHEN** a client requests capabilities with no bridge attached
- **THEN** it receives an empty bridge list plus versions and flags

#### Scenario: Declared voltage

- **WHEN** a client declared 3.3 V on a bus and another one requests capabilities
- **THEN** the second sees the bridge of that bus, its limits and 3300 mV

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

### Requirement: One object per bus

The daemon SHALL publish one D-Bus object for each available bus, with methods to acquire, configure, operate and release it, and MUST remove it when the bus disappears.

#### Scenario: Bridge connected

- **WHEN** an MCP2221 is connected
- **THEN** its I2C, GPIO, ADC and serial buses each have an object, with only the interfaces of their protocol

#### Scenario: Bridge disconnected

- **WHEN** a client calls the object of a bus that no longer exists
- **THEN** it receives an error that names the bus and says to check the connection
