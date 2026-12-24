# Design

## Context

On 2026-12-23 this PC exposed `over_current_count` for 22 USB ports in sysfs, readable without privileges. Some hubs report for all their ports together, and others report nothing.

## Goals / Non-Goals

**Goals:**

- Say only what the kernel reported: the port, the time and the number of events.

**Non-Goals:**

- Measuring current, turning ports off or claiming which device caused it.

## Decisions

### Counter of each port, compared with its value at startup

It does not lose events between two readings and ignores those from before Interpres started. Whether the kernel's event arrives through udev is verified first; otherwise the counter is read while a bridge is in use.

### No automatic reaction

The kernel already cuts the power if it must. Interpres warns and does not close other buses.

## Risks / Trade-offs

- [The hub does not report overcurrent] → Documentation says that no warning does not mean that power is sufficient.
