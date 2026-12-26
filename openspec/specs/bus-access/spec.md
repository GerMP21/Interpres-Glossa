# bus-access Specification

## Purpose
Coordinates access by several clients to each bus and reports hardware failures precisely without blocking the rest of the system.

## Requirements

### Requirement: Exclusive access

The daemon SHALL let only one client operate a bus at a time while others may observe it.

#### Scenario: Busy bus

- **WHEN** a second client tries to lease a bus in use
- **THEN** it receives a busy error identifying the current client

#### Scenario: Client dies

- **WHEN** the leasing client leaves D-Bus
- **THEN** the bus becomes free

### Requirement: Timeout

Every bus operation MUST have a time limit, and its expiry MUST NOT block other buses.

#### Scenario: Peripheral holds the line

- **WHEN** a transfer does not finish in time
- **THEN** the client receives a timeout error and another bus keeps working

### Requirement: Exact error

The daemon SHALL return the errno and its description when the kernel fails, plus the bus and a suggested action.

#### Scenario: Unplugged mid-operation

- **WHEN** the bridge is removed during a transfer
- **THEN** the client receives the kernel error and the result is not reported as success

### Requirement: Unsupported request

The daemon MUST reject any request beyond the bridge's limits before operating.

#### Scenario: Unavailable speed

- **WHEN** 100 kHz is requested on an MCP2221
- **THEN** the request is rejected with a note that it is fixed at 400 kHz

### Requirement: State changes

The daemon SHALL announce every change in the state, the client or the declared voltage of a bus.

#### Scenario: Another client takes the bus

- **WHEN** one client acquires a bus that another one shows as free
- **THEN** the second receives the new state and the name of the program, without asking

#### Scenario: Stuck bus

- **WHEN** an operation times out and its kernel call returns later
- **THEN** clients receive `degraded` and then the state that follows, each within two seconds
