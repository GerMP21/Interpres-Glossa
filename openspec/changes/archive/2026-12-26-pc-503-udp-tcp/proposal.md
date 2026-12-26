# Proposal

## Why

ESP32 boards and industrial equipment send data over UDP or TCP. Listening to a port and sending a test message completes the network part of CU-09.

## What Changes

- UDP listener with source of each datagram.
- TCP client and single-port TCP listener.
- Authorized sending of text and bytes.
- `net udp` and `net tcp` commands.

## Capabilities

### New Capabilities

- `network-messaging`: Listens to and exchanges UDP and TCP messages chosen by the user, preserving their source, order and original bytes.

### Modified Capabilities

None.

## Impact

- Adds a network engine with tokio.
- Depends on: pc-010, pc-101
- PRD references: RF-21, CU-09
