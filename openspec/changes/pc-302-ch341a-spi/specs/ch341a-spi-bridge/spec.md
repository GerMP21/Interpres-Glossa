# Spec Delta

## Purpose

Offers SPI through the CH341A using the official kernel driver, with its limits and voltage risk made explicit.

## ADDED Requirements

### Requirement: Recognition

The system SHALL recognize a CH341A in SPI mode and offer its bus without external modules.

#### Scenario: CH341A connected

- **WHEN** a programmer with identifier 1a86:5512 is plugged in
- **THEN** an SPI bus with its limits appears

### Requirement: Limited binding

The system MUST bind `spidev` only to SPI devices whose parent is a permitted CH341A.

#### Scenario: Internal SPI device

- **WHEN** the PC has another SPI controller
- **THEN** its binding does not change

### Requirement: Voltage

The system MUST warn that some CH341A programmers drive signals at 5 V, and require the voltage to be checked before operating.

#### Scenario: First use

- **WHEN** the user opens SPI on a CH341A
- **THEN** the warning and required confirmation appear

### Requirement: Limits

The bridge SHALL declare the single mode and the devices supported by the driver.

#### Scenario: Another mode

- **WHEN** an unsupported mode is requested
- **THEN** it is rejected with the available mode
