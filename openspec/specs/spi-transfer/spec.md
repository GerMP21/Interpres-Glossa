# spi-transfer Specification

## Purpose
Performs SPI transfers with explicit parameters over any supported bridge and confirms the settings actually applied.

## Requirements

### Requirement: Transfer

The daemon SHALL transmit and receive the same number of bytes in one full-duplex transfer.

#### Scenario: Loop

- **WHEN** MOSI is joined to MISO and 256 different bytes are sent
- **THEN** the same 256 bytes are received

### Requirement: Configuration

The daemon SHALL accept modes 0 to 3, speed and CS, and MUST reject what the bridge does not support.

#### Scenario: Unsupported mode

- **WHEN** the bridge supports only mode 0 and mode 3 is requested
- **THEN** it is rejected before activating CS

### Requirement: Applied speed

The daemon SHALL report the speed accepted by the driver and MUST NOT present it as measured.

#### Scenario: Requested speed

- **WHEN** 10 MHz are requested
- **THEN** the result separates requested, accepted and `unmeasured` effective speed

### Requirement: Authorization

Every free SPI transfer MUST require write authorization.

#### Scenario: Unknown command

- **WHEN** the user sends arbitrary bytes
- **THEN** authorization is requested because the chip could interpret them as a write

### Requirement: Transfer size

The daemon MUST report the maximum transfer and MUST NOT release CS midway without saying so.

#### Scenario: Transfer too large

- **WHEN** the request exceeds the driver's maximum
- **THEN** it is rejected with the limit
