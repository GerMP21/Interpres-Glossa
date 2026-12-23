# Spec Delta

## Purpose

Reads, controls and observes USB bridge GPIO lines, with outputs that become active only after explicit authorization.

## ADDED Requirements

### Requirement: Read lines

The daemon SHALL list lines with their direction and use, and SHALL read values without switching them to output.

#### Scenario: Busy line

- **WHEN** another function is using a line
- **THEN** it is shown as busy and left unchanged

### Requirement: Authorized outputs

The daemon MUST require authorization and a declared voltage before configuring an output.

#### Scenario: Switch a relay

- **WHEN** an authorized client sets line 0 high
- **THEN** the line changes and the action is recorded

### Requirement: Release

The daemon SHALL return the lines it configured to input when the client releases them or disconnects.

#### Scenario: Client dies

- **WHEN** the CLI exits while holding an output
- **THEN** the line returns to input, or the daemon reports that it could not do so

### Requirement: Edges

The daemon SHALL deliver timestamped edges only when the bridge supports them and MUST NOT present polling as edges.

#### Scenario: Bridge without interrupts

- **WHEN** edges are requested on a bridge that lacks them
- **THEN** the request is rejected and periodic reading is suggested
