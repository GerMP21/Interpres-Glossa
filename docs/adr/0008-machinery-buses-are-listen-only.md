# 0008. Machinery buses are listen only

- Status: accepted
- Date: 2026-12-22
- Decided by: Germán
- Source: PRD, "Objetivos del MVP" and SEG-10 to SEG-12; MVP specification, "Seguridad"

## Context

A wrong message on a vehicle or industrial bus can damage equipment or hurt someone.

## Decision

The MVP never writes to machinery. CAN uses the controller's listen-only mode and the transmit code is not compiled. Modbus write functions are blocked.

## Consequences

Adapters that do not announce listen-only mode are rejected. Reading Modbus registers still transmits requests; whether to allow that is open and belongs to `pc-109`.
