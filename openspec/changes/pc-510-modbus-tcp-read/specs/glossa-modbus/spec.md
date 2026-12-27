# Spec Delta

## ADDED Requirements

### Requirement: Network devices apart

Glossa SHALL offer reading over the network on a screen of its own, which opens without connecting to anything, and MUST NOT present it as listening.

#### Scenario: Open the screen

- **WHEN** the user opens Modbus over the network
- **THEN** nothing is sent, and the screen asks for the address, the unit and the registers

#### Scenario: Before reading

- **WHEN** the user starts a reading
- **THEN** the address, the unit, the registers and the warning that it transmits are shown before the confirmation

### Requirement: Repeated reading in sight

While a reading repeats, Glossa MUST show that it transmits, to which device and how often, with the action to stop it.

#### Scenario: Leave the screen

- **WHEN** the user leaves the screen during a repeated reading
- **THEN** the reading stops and the connection is closed
