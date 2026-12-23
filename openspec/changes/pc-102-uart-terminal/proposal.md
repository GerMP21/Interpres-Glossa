# Proposal

## Why

A router's boot console and an industrial scale's output both arrive over a serial port. This covers CU-04 and the RS-232 case with the same engine.

## What Changes

- Serial port opening with speed, data bits, parity and stop bits.
- Live reception with timestamps, and authorized transmission.
- `uart monitor` and `uart send` commands.
- RS-232 cables identified separately from TTL ones when the user declares them.

## Capabilities

### New Capabilities

- `serial-terminal`: Listens and transmits on UART and RS-232 ports with explicit parameters, live output and a complete record.

### Modified Capabilities

None.

## Impact

- Adds the serial engine over `rustix`, which is already a dependency. The udev rules tell ModemManager to ignore the supported adapters.
- Depends on: pc-010, pc-101
- PRD references: RF-12, RF-15, CU-04
