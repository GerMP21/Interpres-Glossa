# device-access-policy Specification

## Purpose
Restricts Interpres to recognized USB bridges and keeps the internal buses of the PC and phone out of its reach.

## Requirements

### Requirement: Allowed bridges

The system SHALL grant the `interpres` user access only to nodes whose parent USB device matches a known bridge by vendor and product.

#### Scenario: Known bridge

- **WHEN** an MCP2221 is connected
- **THEN** the `interpres` user can open its I2C node

#### Scenario: Internal bus

- **WHEN** the `interpres` user tries to open the i801 SMBus
- **THEN** the operating system denies access

### Requirement: Daemon check

The daemon MUST reject a node without an allowed USB bridge as its parent, even if file permissions allow it.

#### Scenario: Loose permissions

- **WHEN** an internal I2C node is world-readable
- **THEN** the daemon does not list it and refuses to open it

### Requirement: Simulated devices

A release binary MUST NOT accept simulated devices.

#### Scenario: Release binary with a simulator

- **WHEN** a release build starts with `i2c-stub` present
- **THEN** the simulated adapter is not listed
