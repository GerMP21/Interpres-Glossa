# Spec Delta

## Purpose

Shows how Interpres is configured and keeps the user's preferences without weakening any safety rule.

## ADDED Requirements

### Requirement: Flags

Glossa SHALL show the state of each flag, what it enables and how to change it, and MUST NOT offer to change it directly.

#### Scenario: CAN is off

- **WHEN** the user opens Settings with `can_listen` off
- **THEN** it appears as off, with its purpose, its risk and the line to edit

### Requirement: Usual voltage

Glossa SHALL preselect the usual voltage, and MUST still ask for confirmation for each circuit.

#### Scenario: First write

- **WHEN** the usual voltage is 3.3 V and the user writes for the first time
- **THEN** the voltage dialog appears with 3.3 V selected and nothing is written until it is confirmed

### Requirement: Renderer

Glossa SHALL let the user choose the renderer and show which one is in use.

#### Scenario: Renderer that fails

- **WHEN** the chosen renderer prevented the last start
- **THEN** Glossa starts with the automatic one and explains it

### Requirement: Network state

Settings MUST show whether the network API is off, available or sharing.

#### Scenario: API off

- **WHEN** `net_api` is off
- **THEN** Settings says that nothing listens on the network
