# Proposal

## Why

The difference between listening and transmitting a read request has to be obvious on screen, because choosing wrong can disturb an installation.

## What Changes

- Separate modes for listening and active reading.
- Register table with units.
- Prior-listening progress and result.
- Register map loading.

## Capabilities

### New Capabilities

- `glossa-modbus`: Presents Modbus RTU traffic and readings while clearly separating passive listening from requests that transmit on the bus.

### Modified Capabilities

None.

## Impact

- Adds the Modbus screen.
- Depends on: pc-109, pc-204
- PRD references: CU-07, GUI-03, screen 8
