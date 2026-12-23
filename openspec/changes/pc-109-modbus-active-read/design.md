# Design

## Context

Proposed default, pending Germán's confirmation: passive listening first and active reading only by explicit choice. Silence during prior listening does not prove there is no other master.

## Goals / Non-Goals

**Goals:**

- Make transmission clear to the user and limit what can be sent.

**Non-Goals:**

- Any Modbus write, automatic device scans or Modbus TCP.

## Decisions

### Closed type for functions

The request builder accepts only four variants. There is no function that accepts an arbitrary code.

### Prior listening of ten seconds by default

The user can extend it for slow masters but not disable it. The time is a proposal to review on the bench.

### No automatic retries

A retry adds traffic; the user decides whether to repeat.

### Log every request

Requests go in `transacciones.jsonl` and also in `escrituras.log`, marked as a read that transmits.

## Risks / Trade-offs

- [A master that polls every few minutes goes unnoticed] → The confirmation says so and asks the user to check for a PLC.
- [Reading certain registers changes state] → Warn that the manufacturer's manual must be checked.
