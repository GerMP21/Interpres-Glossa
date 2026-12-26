# glossa-devices Specification

## Purpose
Shows connected equipment and guides the user from a protocol to a bridge that can provide it.

## Requirements

### Requirement: Live device list

Glossa SHALL update the device list when a bridge connects or disconnects.

#### Scenario: Bridge connected

- **WHEN** an MCP2221 is plugged in
- **THEN** it appears with its buses and limits without refreshing

### Requirement: Protocol filter

Choosing a protocol SHALL show only the buses that offer it.

#### Scenario: SPI without a bridge

- **WHEN** SPI is chosen with only an MCP2221 connected
- **THEN** no bus is shown and the user is told which bridge is needed

### Requirement: Voltage state

Glossa MUST show whether voltage is declared, measured or unknown.

#### Scenario: Unknown voltage

- **WHEN** a bridge neither measures voltage nor has one declared
- **THEN** it says "unknown" and offers to declare it

### Requirement: Disabled functions

Glossa SHALL explain why a protocol is unavailable when its flag is off.

#### Scenario: CAN off

- **WHEN** `can_listen` is disabled
- **THEN** CAN appears as disabled with an explanation, not as a connection failure
