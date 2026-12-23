# Proposal

## Why

Reading an inverter or tank needs a request, which does transmit on RS-485. The documents call this listening, so it is kept separate, explicit and protected against an existing master.

## What Changes

- Reads with functions 01, 02, 03 and 04.
- Prior listening to detect another master.
- Explicit confirmation that the tool will transmit.
- `modbus read` command with register maps and units.

## Capabilities

### New Capabilities

- `modbus-reading`: Reads data from Modbus RTU devices when there is no other master, while preventing any function that writes to the device.

### Modified Capabilities

None.

## Impact

- Extends the Modbus engine, polkit actions and CLI.
- Depends on: pc-010, pc-108
- PRD references: RF-16, SEG-11, SEG-12, CU-07, PRU-21
