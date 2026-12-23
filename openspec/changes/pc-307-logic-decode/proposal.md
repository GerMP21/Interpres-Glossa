# Proposal

## Why

A waveform alone does not say what went wrong. Decoding I2C, SPI and UART over the capture points directly to the message with the error.

## What Changes

- Decoding with sigrok decoders.
- Annotations with start and end times.
- Errors and incomplete frames marked.
- `logic decode` command.

## Capabilities

### New Capabilities

- `logic-decoding`: Decodes protocols from a logic capture and links every message and error to the samples that support it.

### Modified Capabilities

None.

## Impact

- Uses `libsigrokdecode` through `sigrok-cli`; adds an annotation format to the session.
- Depends on: pc-306
- PRD references: RF-24, RF-32
