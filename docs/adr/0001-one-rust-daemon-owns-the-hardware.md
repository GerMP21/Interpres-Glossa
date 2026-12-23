# 0001. One Rust daemon owns the hardware

- Status: accepted
- Date: 2026-12-22
- Decided by: Germán
- Source: PRD, "Decisiones de partida" and "Arquitectura"

## Context

Several clients (Glossa, the CLI and a remote computer) need the same buses, with the same safety rules.

## Decision

Interpres, a daemon written in Rust, is the only program that opens the buses. Hardware is reached through kernel drivers and standard interfaces. Android with root was discarded.

## Consequences

Each protocol and safety rule is written once. Clients cannot work without the daemon.
