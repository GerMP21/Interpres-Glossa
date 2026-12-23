# 0005. USB bridges supported in the MVP

- Status: accepted
- Date: 2026-12-22
- Decided by: Germán
- Source: PRD, "Decisiones de partida" and "Puentes USB"

## Context

A phone exposes no bus pins, so external USB bridges are needed.

## Decision

The MVP supports the MCP2221, CP2112, USB-CAN adapters and, as experimental, the CH347. The FT232H is left for later because the kernel offers only its UART.

## Consequences

SPI depends on an out-of-tree CH347 driver that Germán takes on and tests on the PC first.
