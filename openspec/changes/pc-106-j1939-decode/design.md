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

### Losses make a long message doubtful

If frames were lost while the packets of a message arrived, some of them could belong to the next message. It is shown as incomplete, even if no number is missing. In a recording, the losses come from `transacciones.jsonl`, and everything in the five seconds before each one is doubtful.

### The CLI decodes

The daemon already delivers and records the raw frames, so decoding in the client needs no privileges and works the same with a file, without the daemon.

## Risks / Trade-offs

- [Manufacturer-specific parameters] → Show PGN and raw bytes as unknown.
- [A public definition is wrong] → Contrast each one with two sources or mark it unverified. The first table comes from published documents of Hatz and Scania engines.
