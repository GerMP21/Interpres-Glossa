# Design

## Context

This PC has an active Intel Bluetooth radio and BlueZ 5.88. Subscribing writes a configuration descriptor on the remote device.

## Goals / Non-Goals

**Goals:**

- The same operations on the PC and phone, because BlueZ abstracts the radio.

**Non-Goals:**

- Writing characteristics, pairing with keys or acting as a peripheral.
- Saving HCI traffic as btsnoop. The specification includes it in the BLE flow and the PRD leaves it to be confirmed. Reading HCI traffic apparently needs `CAP_NET_RAW`, which would break the rule that the daemon only has `CAP_NET_ADMIN`. Germán decides before this change is closed.

## Decisions

### `bluer` instead of direct D-Bus calls

It is BlueZ's official crate and handles object lifecycles. The C dependency is accepted only here.

### Do not stop another program's scan

BlueZ shares discovery; the daemon closes only its own session.

### Fake BlueZ first, virtual controller later

A fake BlueZ service on D-Bus covers local tests in Docker. BlueZ's `btvirt` with a known peripheral needs a kernel module and runs in `pc-900`. The real radio is a separate manual test.

## Risks / Trade-offs

- [Random addresses change] → Show the address type and do not claim that two addresses are the same device.
- [`btvirt` must be compiled from source] → Pin the version and cache the result in `pc-900`.
