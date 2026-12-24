# Proposal

## Why

A waveform alone does not say what went wrong. Decoding I2C, SPI and UART over the capture points directly to the message with the error. The documents of 2026-12-23 require these decoders to be our own, so that others can also use them.

## What Changes

- I2C, SPI and UART decoders in `interpres-decoders`, written from the specifications of each protocol.
- Reader of `.sr` files.
- Annotations with start and end times.
- Errors and incomplete frames marked.
- `logic decode` command.

## Capabilities

### New Capabilities

- `logic-decoding`: Decodes protocols from a logic capture and links every message and error to the samples that support it.

### Modified Capabilities

None.

## Impact

- Adds three decoders without dependencies, a `.sr` reader in `interpres-common` and an annotation format to the session.
- Depends on: pc-306, pc-213
- PRD references: RF-24, RF-32, Licenses
