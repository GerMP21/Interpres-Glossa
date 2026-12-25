# Design

## Context

This PC has an active Intel Bluetooth radio and BlueZ 5.88. Subscribing writes a configuration descriptor on the remote device.

## Goals / Non-Goals

**Goals:**

- The same operations on the PC and phone, because BlueZ abstracts the radio.

**Non-Goals:**

- Writing characteristics, pairing with keys or acting as a peripheral.
- Saving HCI traffic as btsnoop, which is `pc-507`.

## Decisions

### `zbus` instead of `bluer`

The first plan was `bluer`. BlueZ is a D-Bus service and the daemon already has a D-Bus connection, so `bluer` would add a second D-Bus library and the C library `libdbus`, which also has to be built for musl in `pc-902`. The few calls that are needed fit in one module.

### Notifications through a socket

`AcquireNotify` gives a socket with one packet for each notification, which keeps their order and limits and fits the capture engine. `StartNotify` is not used as an alternative: it announces changes of a property that a read also changes, so a read could be recorded as a notification. If another program is already subscribed, the error says so.

### A subscription is recorded before it happens

It writes a descriptor on the other device, so it passes through the authorization point and its intent is on the disk first. It asks for the permission to read, not the one to write, because it changes no value of the device, and it declares no voltage because no circuit is driven. The session counts it as a request.

### One client for each connected device

As with buses. The daemon closes only the connections that it opened, so a headset that was already in use stays connected.

### Only devices heard in a scan

BlueZ remembers devices from other days. They are not listed as if they were near, and connecting needs one that was heard in a scan or is already connected.

### Do not stop another program's scan

BlueZ shares discovery; the daemon closes only its own session.

### Fake BlueZ first, virtual controller later

A fake BlueZ service on D-Bus covers local tests in Docker. BlueZ's `btvirt` with a known peripheral needs a kernel module and runs in `pc-900`. The real radio is a separate manual test.

## Risks / Trade-offs

- [Random addresses change] → Show the address type and do not claim that two addresses are the same device.
- [`btvirt` must be compiled from source] → Pin the version and cache the result in `pc-900`.
