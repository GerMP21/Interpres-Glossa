# Design

## Context

The proposal that remote access be read-only is a recommendation in the PRD, not a closed decision by Germán. How to reach a phone outside the local network is also open; here the technician chooses the tunnel.

## Goals / Non-Goals

**Goals:**

- The technician always knows who is watching and can cut access with one tap.

**Non-Goals:**

- Voice, chat, screen sharing or remote commands.

## Decisions

### The client library abstracts local and remote

The remote implementation has only the read interface, so screens can adapt to its capabilities.

### QR generated locally

No online service receives the code. Text is also available for sharing by another channel.

### Remembered devices without token

Name and fingerprint are kept; a new token is requested for each session.

## Risks / Trade-offs

- [The technician shares the code publicly] → Short expiry, one client per code by default and immediate revocation.
