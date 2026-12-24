# Design

## Context

The research proposes transceivers compatible with `mceusb`, without having tested them. Their option, `CONFIG_IR_MCEUSB`, is not among the PRD's lines for Nura and must be added to the request.

## Goals / Non-Goals

**Goals:**

- Repeat a recorded code exactly as it was measured.

**Non-Goals:**

- A database of brands, continuous sending or decoding every protocol.

## Decisions

### Raw times first

They are saved and repeated without understanding the protocol. If the kernel recognizes it, its name is an additional field.

### Sending is a write

It needs authorization and is recorded before it happens, but does not ask for a voltage because it drives no circuit.

## Risks / Trade-offs

- [Germán has no transceiver] → Simulate with a pseudo-device in Docker and leave the hardware task open; version 0.1 does not wait for it.
