# Spec Delta

## Purpose

Offers the experimental interfaces of the CH347 as one bridge and makes missing drivers, limits and test status explicit.

## ADDED Requirements

### Requirement: Experimental flag

The daemon MUST ignore the CH347's SPI, I2C and GPIO interfaces while `ch347` is off.

#### Scenario: Flag off

- **WHEN** a CH347 is connected with the flag off
- **THEN** it appears as a disabled experimental bridge with instructions for enabling it

### Requirement: Missing module

The daemon SHALL distinguish a missing module from a missing bridge.

#### Scenario: Module not installed

- **WHEN** a CH347 is connected without its module
- **THEN** the bridge appears with its UART and explains that the module is missing

### Requirement: One bridge

SPI, I2C, GPIO and UART SHALL appear grouped under the same bridge.

#### Scenario: Full connection

- **WHEN** a CH347 with the module is connected
- **THEN** one bridge appears with its available buses

### Requirement: Chip mode

The daemon SHALL show only the interfaces of the active chip mode.

#### Scenario: Mode without SPI

- **WHEN** a CH347T is configured in a mode without SPI
- **THEN** SPI is not offered and the required mode is explained

### Requirement: Experimental warning

Every client SHALL show that the bridge is experimental before its first use.

#### Scenario: First SPI transfer

- **WHEN** the user opens SPI on a CH347
- **THEN** the experimental status is shown
