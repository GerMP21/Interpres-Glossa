# Design

## Context

The daemon's service will be hardened in `pc-901`; its network rules must allow only this requested use and the remote API.

## Goals / Non-Goals

**Goals:**

- Deliver raw data, without guessing the protocol.

**Non-Goals:**

- Port scanning, capturing other devices' traffic, TLS or Modbus TCP.

## Decisions

### Sockets inside the daemon

Keeps one record, live channel and authorization for all clients.

### Listen only while the client is subscribed

The port closes on leaving, so no service remains exposed.

### Sending counts as a write

Uses the same authorization, but does not ask for voltage because no circuit is involved.

## Risks / Trade-offs

- [The firewall blocks incoming traffic] → Tell the user when nothing arrives; do not modify firewall rules.
