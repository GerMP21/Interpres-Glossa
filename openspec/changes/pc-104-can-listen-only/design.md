# Design

## Context

`vcan` does not offer listen-only mode, so it must be rejected in release builds. It is still needed to test reception.

## Goals / Non-Goals

**Goals:**

- Make transmission impossible through the product's normal paths.

**Non-Goals:**

- Protecting against another privileged program on the same PC.

## Decisions

### Two independent barriers

Controller mode and a receive-only wrapper that does not expose the library's write function. Neither replaces the other.

### Confirm by reading back from the kernel

Accepting the configuration request is not enough; query the active mode before and after bringing it up.

### `vcan` only with the `sim` feature

Release tests assert that it is rejected. Mode negotiation is tested with recorded netlink replies.

### Capability only for the daemon

`CAP_NET_ADMIN` is assigned by the unit, with no setuid helper.

## Risks / Trade-offs

- [The adapter announces the mode but does not honor it] → PRU-20 checks each supported model with an external analyzer.
- [Wrong bit rate] → In listen-only it does not disturb the bus; report errors and do not guess the speed.
