# Spec Delta

## ADDED Requirements

### Requirement: Bus released before a read

If the bridge releases the bus between a write and a read, the daemon SHALL say so with the result and in the session.

#### Scenario: Register read with such a bridge

- **WHEN** a register is read through a bridge that releases the bus
- **THEN** the bytes come with a notice that a chip that needs a repeated start may answer something else

#### Scenario: Bridge that keeps the bus

- **WHEN** the same register is read through an MCP2221
- **THEN** there is no such notice
