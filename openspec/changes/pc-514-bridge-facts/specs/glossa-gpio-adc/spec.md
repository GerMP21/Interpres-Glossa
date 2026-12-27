# Spec Delta

## ADDED Requirements

### Requirement: Channels of the bridge

Glossa SHALL show every analog channel that the bridge has, and MUST NOT show notes about the pins of another model.

#### Scenario: More than three channels

- **WHEN** a bridge with four analog channels is opened
- **THEN** the four appear

#### Scenario: Another model

- **WHEN** the bridge is not an MCP2221
- **THEN** no text mentions GP1 or GP3 of the MCP2221

### Requirement: Kept lines

Glossa SHALL show the lines that the bridge keeps for something else with the reason, and MUST NOT offer to change them.

#### Scenario: Line of SPI

- **WHEN** a line belongs to the SPI bus of the same bridge
- **THEN** it appears as used by SPI, without the action to make it an output
