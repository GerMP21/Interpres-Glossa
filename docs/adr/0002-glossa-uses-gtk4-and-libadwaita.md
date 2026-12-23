# 0002. Glossa uses GTK4 and libadwaita

- Status: accepted
- Date: 2026-12-22
- Decided by: Germán
- Source: PRD, "Decisiones de partida"; MVP specification, "Glossa, la app"

## Context

The app must work on a phone running Phosh and on a laptop.

## Decision

Glossa is a native GTK4 and libadwaita application written in Rust.

## Consequences

One adaptive interface covers both sizes. Performance on the phone GPU still has to be measured.
