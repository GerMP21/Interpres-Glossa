# Spec Delta

## Purpose

Shows the LoRa nodes that a board hears, what they measure and what the board does by itself, and lets the user choose which nodes to save.

## ADDED Requirements

### Requirement: State of the board

Glossa SHALL show the firmware, the region and whether the board transmits by itself, before the list of nodes.

#### Scenario: Transmission on

- **WHEN** the board can transmit
- **THEN** the notice says it with text, and stays visible during the reception

### Requirement: List of nodes

Glossa SHALL show one row for each node that sent telemetry, with its last values, how long ago they arrived and whether it is saved. Every node SHALL start as not saved.

#### Scenario: Save a node

- **WHEN** the user turns on saving for a node
- **THEN** its row says that it is saved, and the others still say that they are not

### Requirement: Waiting is explained

While no telemetry arrives, Glossa SHALL say how long it has listened and that nodes send every 30 minutes unless they are configured otherwise.

#### Scenario: First minutes

- **WHEN** the reception starts and nothing was heard
- **THEN** the screen shows the time that has passed, and not an error

### Requirement: Nodes without seeing the screen

Glossa SHALL give each row a name that a screen reader can read, with the node, its values and whether it is saved.

#### Scenario: Screen reader

- **WHEN** a person uses the screen with a screen reader
- **THEN** they can start, choose a node and hear its values
