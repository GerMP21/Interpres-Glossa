# remote-access Specification

## Purpose
Exposes a read-only view of Interpres to authorized computers, disabled by default and restricted to the chosen network.

## Requirements

### Requirement: Off by default

The daemon MUST NOT listen on the network until the user enables the flag and starts sharing.

#### Scenario: Clean installation

- **WHEN** the daemon starts with its default configuration
- **THEN** there is no listening port

### Requirement: Mandatory token

Every connection MUST present a valid token before receiving any data.

#### Scenario: Without token

- **WHEN** a client connects without a token
- **THEN** the connection closes without revealing buses or versions

#### Scenario: Revoked token

- **WHEN** the technician revokes the token of a connected client
- **THEN** that connection closes immediately

### Requirement: Read only

The remote API MUST NOT offer writes, transmitting reads, lease changes, configuration or export.

#### Scenario: Remote write

- **WHEN** a client requests an I2C write or Modbus read
- **THEN** the API responds that the method does not exist and nothing is transmitted

### Requirement: Restricted network

The daemon MUST listen only on the chosen interface and reject addresses outside its local network.

#### Scenario: External address

- **WHEN** a connection arrives from another network
- **THEN** it is rejected even with a valid token

### Requirement: Visible state

The daemon SHALL report when it is sharing, on which address and with how many clients.

#### Scenario: Client connects

- **WHEN** a remote client joins
- **THEN** local clients see the new state
