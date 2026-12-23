# Design

## Context

This PC has an active Intel Bluetooth radio and BlueZ 5.88. Subscribing writes a configuration descriptor on the remote device.

## Goals / Non-Goals

**Goals:**

- The same operations on the PC and phone, because BlueZ abstracts the radio.

**Non-Goals:**

- Writing characteristics, pairing with keys or acting as a peripheral.
- Saving HCI traffic as btsnoop; its format and required privilege are still open.

## Decisions

### `bluer` instead of direct D-Bus calls

It is BlueZ's official crate and handles object lifecycles. The C dependency is accepted only here.

### Do not stop another program's scan

BlueZ shares discovery; the daemon closes only its own session.

### Tests with a virtual controller

Use BlueZ's `btvirt` in the VM with a known peripheral. The real radio is a separate manual test.

## Risks / Trade-offs

- [Random addresses change] → Show the address type and do not claim that two addresses are the same device.
- [`btvirt` must be compiled from source] → Pin the version and cache the result; if it fails, use a fake BlueZ service on D-Bus.
