# Design

## Context

Outside the local network the technician chooses the tunnel. Plain WebSocket does not protect the token or data from other devices on the same network.

## Goals / Non-Goals

**Goals:**

- Deny by construction rather than by a list of forbidden operations.

**Non-Goals:**

- Remote commands, access through a proprietary cloud or automatic tunnels.

## Decisions

### Separate read-only interface

The network server receives an object with only read methods. It does not hold a reference to the write engine.

### TLS with a self-signed certificate and fingerprint

The pairing code includes address, token and certificate fingerprint. The client rejects another fingerprint.

### Random 256-bit token, stored hashed

Shown once, with an expiry of eight hours by default. Comparison is constant-time.

### Tunnels only when explicitly permitted

A tunnel is an interface the technician selects; its network counts as local only for that session.

## Risks / Trade-offs

- [Exposed session data] → Share only the active session unless the technician chooses another.
- [Brute force or resource exhaustion] → Limit attempts, connections and message size, and record failures.
