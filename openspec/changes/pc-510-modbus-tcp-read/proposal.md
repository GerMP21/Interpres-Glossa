# Proposal

## Why

Many PLCs, meters and inverters answer Modbus over the network instead of a serial line. A technician needs no adapter for them, only the address, but Interpres can only read Modbus RTU today.

## What Changes

- Read coils and registers of one device over Modbus TCP, with functions 01 to 04 only, as in Modbus RTU.
- Ask for a confirmation for each device, saying that reading transmits and what it can affect.
- Use the same register maps, with names, scales and units.
- Send one request at a time, never repeat it, and limit how often a device is asked.
- Commands `modbus tcp read`, and a screen in Glossa.
- **The rule of listening first is limited to serial lines.** On a network there is no shared line to listen to. Germán decided it on 2026-12-26.

It does not write, search the network for devices, act as a Modbus server, listen to the traffic of others, or use Modbus over TLS.

## Capabilities

### New Capabilities

- `modbus-tcp-reading`: Reads one Modbus device over the network with functions that cannot write, with a confirmation and without loading it.

### Modified Capabilities

- `modbus-reading`: listening before the first request applies to serial lines, where it is possible.
- `glossa-modbus`: adds reading over the network, apart from the serial ports.

## Impact

- Adds the frames of Modbus TCP to `interpres-decoders`, a method in the D-Bus interface of Modbus, and a polkit action of its own.
- Uses the flag `modbus_read`, which is off by default.
- Changes the safety rule 2 of `CLAUDE.md`, the page of the safety rules and `docs/security.md`, with a decision record that completes ADR 0010.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-109, pc-208, pc-503
- PRD references: it extends RF-16, SEG-11 and SEG-12 with Germán's decision. The specification left Modbus TCP for stage 2
