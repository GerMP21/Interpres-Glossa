# Proposal

## Why

In a plant with a PLC already acting as master, sending requests can cause collisions. Passive listening shows what is happening without altering the bus and covers EJ-03.

## What Changes

- Passive Modbus RTU capture over RS-485.
- Request and response matching.
- Detection of an active master.
- `modbus sniff` command.

## Capabilities

### New Capabilities

- `modbus-listening`: Interprets the traffic of an existing Modbus RTU network without transmitting, including requests, responses, errors and silences.

### Modified Capabilities

None.

## Impact

- Adds the RTU decoder to `interpres-proto` and uses the serial engine.
- Depends on: pc-102
- PRD references: RF-16, SEG-12, EJ-03, EJ-06, EJ-07, EJ-08
