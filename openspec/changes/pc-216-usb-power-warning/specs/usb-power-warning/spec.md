# Spec Delta

## Purpose

Tells the technician when the kernel reports a USB power problem that can explain a failure.

## ADDED Requirements

### Requirement: Warning

The system SHALL warn when the overcurrent counter of a USB port increases, with the port, the time and the bridges connected to that hub.

#### Scenario: Short circuit

- **WHEN** the kernel reports overcurrent on the port of an MCP2221
- **THEN** Glossa and the CLI show the warning with that bridge and suggest disconnecting the circuit and using a powered hub

### Requirement: No false cause

The warning MUST NOT claim which device caused the problem when the hub reports for several ports.

#### Scenario: Shared report

- **WHEN** a hub with two bridges reports overcurrent for all its ports
- **THEN** both bridges appear as possibly affected

### Requirement: Record

The event SHALL be recorded in the open session.

#### Scenario: During a read

- **WHEN** overcurrent happens during a scan
- **THEN** the session has the event with its time, next to the failed operation
