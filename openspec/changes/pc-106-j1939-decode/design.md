# Design

## Context

The complete PGN table is a paid SAE document. The kernel J1939 stack may take part in the protocol, which is unnecessary for listening.

## Goals / Non-Goals

**Goals:**

- Decode live traffic and recordings with the same code.

**Non-Goals:**

- Sending requests, claiming addresses or distributing SAE tables.

## Decisions

### Decode from raw CAN frames

It keeps the receive-only wrapper as the only path. The kernel J1939 socket is not used in the MVP.

### Own decoder behind an interface

The `sae-j1939-rs` crate is young. The passive subset is small and can be tested with recorded frames.

### Definitions with documented source

Include only publicly available definitions and record the source of each. Do not copy paid tables.

## Risks / Trade-offs

- [Manufacturer-specific parameters] → Show PGN and raw bytes as unknown.
- [A public definition is wrong] → Contrast each one with two sources or mark it unverified.
