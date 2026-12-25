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

A client that opens a page or a command owns its port: the daemon closes it when that client leaves, and Glossa when its page is left.

### One kind of stream for the three modes

UDP, a TCP connection and a TCP listener send the same records: something arrived, from whom, or a connection opened, closed or failed. A listener only receives, and accepts up to 16 connections. TCP blocks are marked as such, because they are not messages.

### Opening needs the permission to read, sending the one to write

Connecting transmits no data that the user wrote. The daemon only accepts addresses; the client resolves names and shows the address before it is used.

## Risks / Trade-offs

- [The firewall blocks incoming traffic] → Tell the user when nothing arrives; do not modify firewall rules.
