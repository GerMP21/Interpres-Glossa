# Proposal

## Why

SPI depends on an experimental driver, but the engine only needs the standard `spidev` interface. Building it separately lets it be tested before the CH347 works.

## What Changes

- Full-duplex transfers with modes 0 to 3, speed and CS.
- SPI simulator inside the daemon for tests.
- `spi transfer` command and interactive syntax.
- MOSI-to-MISO loop test.

## Capabilities

### New Capabilities

- `spi-transfer`: Performs SPI transfers with explicit parameters over any supported bridge and confirms the settings actually applied.

### Modified Capabilities

None.

## Impact

- Adds the SPI engine with `spidev`, extends the grammar and the CLI.
- Depends on: pc-014, pc-213
- PRD references: RF-11, PRU-03
