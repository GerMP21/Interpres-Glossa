# 0006. Sessions use open file formats

- Status: accepted
- Date: 2026-12-22 and 2026-12-23
- Decided by: Germán
- Source: PRD, "Sesiones y registros"

## Context

Clients must be able to open results without Glossa, and the tool must not invent signals it did not measure.

## Decision

A session is a directory with a metadata file, candump logs for CAN, `.sr` files only for logic analyzer captures and, since December 23, `transacciones.jsonl` for bridge transactions.

## Consequences

Files are the source of truth. The TOML metadata format and btsnoop for BLE are recommendations, not part of this decision.
