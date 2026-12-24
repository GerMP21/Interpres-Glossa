# Proposal

## Why

The terminal is the most used screen when opening a router. It must show boot output in real time and allow typing without altering the data.

## What Changes

- Live text and hexadecimal terminal.
- Speed detection with candidates.
- Text and byte transmission.
- Declaration of TTL or RS-232.
- Optional time marks in the terminal.

## Capabilities

### New Capabilities

- `glossa-serial`: Provides a touch serial terminal with speed detection and faithful views of text and bytes.

### Modified Capabilities

None.

## Impact

- Adds the UART and RS-232 screen.
- Depends on: pc-103, pc-203, pc-204
- PRD references: CU-04, RF-12, RF-15, screen 6
