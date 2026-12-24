# Proposal

## Why

Backing up a router's firmware before touching it is one of the services the product enables. The copy must be correct and verifiable, which covers CU-03.

## What Changes

- JEDEC ID identification.
- Complete dump with progress and cancellation.
- SHA-256 and double-read verification.
- `flash identify` and `flash dump` commands.

## Capabilities

### New Capabilities

- `spi-flash-reading`: Identifies SPI flash memories and produces verifiable copies, without offering any operation that modifies their content.

### Modified Capabilities

None.

## Impact

- Adds a flash engine over SPI and session files. The parser of JEDEC ID and SFDP and the chip table go in `interpres-decoders`.
- Depends on: pc-301, pc-213; for hardware acceptance, pc-302 or pc-304
- PRD references: RF-11, CU-03, EJ-02, EJ-11, EJ-12, M3 criterion
