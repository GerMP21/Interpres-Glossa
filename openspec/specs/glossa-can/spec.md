# glossa-can Specification

## Purpose
Presents CAN, J1939 and ISOBUS traffic clearly while keeping the listen-only state and capture quality visible.

## Requirements

### Requirement: Listen-only visible

Glossa MUST always show the listen-only state confirmed by the daemon while a CAN bus is open.

#### Scenario: Mode lost

- **WHEN** the daemon reports that listen-only was lost
- **THEN** the view stops and explains that the capture closed

### Requirement: Isolation

Glossa MUST show the isolation reminder before opening a machinery bus.

#### Scenario: Open CAN

- **WHEN** the user opens CAN
- **THEN** the requirement appears before starting the capture

### Requirement: Live table

Glossa SHALL update one row per identifier with count, period and data.

#### Scenario: Heavy traffic

- **WHEN** frames arrive at the test's maximum load
- **THEN** rows update smoothly and the loss counter stays visible

### Requirement: Interpreted data

Glossa SHALL distinguish decoded, unknown, unavailable and incomplete values.

#### Scenario: Unknown PGN

- **WHEN** a manufacturer-specific PGN arrives
- **THEN** it shows PGN and bytes as unknown

### Requirement: No transmission

The CAN screen MUST NOT contain controls for sending frames.

#### Scenario: Inspect options

- **WHEN** the user goes through every CAN action
- **THEN** none transmits
