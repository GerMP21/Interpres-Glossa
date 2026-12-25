# Design

## Context

The research proposes transceivers compatible with `mceusb`, without having tested them. Their option, `CONFIG_IR_MCEUSB`, is not among the PRD's lines for Nura and must be added to the request.

## Goals / Non-Goals

**Goals:**

- Repeat a recorded code exactly as it was measured.

**Non-Goals:**

- A database of brands, continuous sending or naming the protocol of a code.

## Decisions

### Raw times first

They are saved and repeated without understanding the protocol. The kernel can name some protocols, but only by changing the mode of the device, and nothing here needs the name.

The files use the text that `ir-ctl(1)` documents, so another program can read them. An incomplete code has a comment with the reason, and is refused.

### What makes a code complete

The receiver must report the silence after it. It is incomplete if the receiver lost data, the time ended first, it lasts more than 1 s, which is what the kernel can send, or it has fewer than 7 pulses. A code covered in the middle can look whole, and the guide says so.

### The transceiver is provisional

The table has the Philips eHome transceiver, `0471:0815`, one of the devices of the driver `mceusb`. Nobody has tried it. Germán chooses the real one in 1.1, and changing it is one entry.

### Sending is a write

It needs authorization and is recorded before it happens, but does not ask for a voltage because it drives no circuit.

## Risks / Trade-offs

- [Germán has no transceiver] → Test against `rc-loopback` of the kernel in the VM (`5-infrared`) and leave the hardware task open; version 0.1 does not wait for it.
