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

### WebSocket without a web server

Implemented on 2026-12-24 with `tokio-tungstenite`, `tokio-rustls` and `rcgen`, instead of the `axum` and `jsonrpsee` planned. There is one path, four methods and two kinds of notification. A web server and a JSON-RPC framework would add many dependencies to the only part that strangers can reach, and `jsonrpsee` would also decide its limits for us. The messages are still JSON-RPC 2.0.

### TLS with a self-signed certificate and fingerprint

The pairing code includes address, token and certificate fingerprint. The client rejects another fingerprint. The certificate is new each time that somebody shares and only exists in memory, so there is no key to protect on the disk. Only TLS 1.3 is accepted.

### A thread of its own

Added on 2026-12-25. The daemon delivers live data to local programs from one thread. Encrypting for a viewer shared it, so a flood of 12 MB with a viewer made a local program lose records in 11 of 12 runs with musl, and in none without a viewer. The losses were counted, and the recording was complete. Remote access now has its own thread, and the same test passed 15 times of 15.

### Random 256-bit token, stored hashed

Shown once, with an expiry of eight hours by default. Comparison is constant-time.

### Sharing belongs to the program that started it

If that program ends, sharing ends. No computer stays shared because somebody forgot it. The server closes with the code 4001 when the technician ends an access, so that the other side does not try again.

### Tunnels only when explicitly permitted

A tunnel is an interface the technician selects; its network counts as local only for that session.

## Risks / Trade-offs

- [Exposed session data] → Share only the active session unless the technician chooses another.
- [Brute force or resource exhaustion] → Limit attempts, connections and message size, and record failures.
