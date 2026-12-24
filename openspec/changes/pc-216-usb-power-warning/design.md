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

It does not lose events between two readings and ignores those from before Interpres started. The kernel sends a udev event of the hub each time a counter changes, with `OVER_CURRENT_PORT` and `OVER_CURRENT_COUNT` (`Documentation/ABI/testing/sysfs-bus-usb`, and `port_over_current_notify` in `drivers/usb/core/hub.c`, read for 6.18). The daemon already listens to those events for hotplug, so it reads every counter again at each one. It does not poll.

### Both halves of a USB 3 connector

A connector is one port of a USB 2 hub and another of a USB 3 hub, which sysfs joins with `peer`. The bridges are in the first, and either can report, so the warning includes the bridges of both.

### New record in the session

`overcurrent` is a type of record in version 2 of the session format, not a loss, because no data is known to be missing.

### No automatic reaction

The kernel already cuts the power if it must. Interpres warns and does not close other buses.

## Risks / Trade-offs

- [The hub does not report overcurrent] → Documentation says that no warning does not mean that power is sufficient.
