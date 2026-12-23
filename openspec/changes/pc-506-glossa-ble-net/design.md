# Design

## Context

Daemon engines already record and limit operations.

## Goals / Non-Goals

**Goals:**

- Reuse the console, live log and device list.

**Non-Goals:**

- Writing BLE characteristics or managing WiFi connections.

## Decisions

### Stable list during scanning

Reorder by signal only on request, so a device does not move under the finger.

### Signal graph with its real unit

Percentage and dBm use different axes and are never mixed.

### Screens separate from USB bridges

Radios appear on Home, but do not show voltage or wiring.

## Risks / Trade-offs

- [Many nearby devices] → Filter by name, service and minimum signal; keep the full count visible.
