# Design

## Context

Confirmed by Germán on 2026-12-23: passive listening first and active reading only by explicit choice. Silence during prior listening does not prove there is no other master.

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

### Anything heard before the first request refuses the reading

A master at another speed or format looks like noise, so a single byte is enough. After the first request, groups of fewer than four bytes are tolerated: they cannot be a message, and RS-485 lines have such noise when a device stops speaking.

### One watch over everything that arrives

The capture that records the port also gives every byte to the decoder, between requests too. A request of somebody else, or an answer that nobody asked for, closes the port. A repetition of our own request is tolerated once, because some adapters return what they send.

### A separate transmitter and a separate permission

`uart.send` cannot use a port that was opened to read, and the permission to write does not allow requests, nor the opposite. Reading always asks for confirmation.

### A late answer never belongs to the next request

Answers have no number. After a missing answer, the next request waits for the same time again, and what arrives meanwhile is discarded.

### The two registers of a 32-bit number have no default order

A wrong order gives values that look possible, so the map must say it.

## Risks / Trade-offs

- [A master that polls every few minutes goes unnoticed] → The confirmation says so and asks the user to check for a PLC.
- [Reading certain registers changes state] → Warn that the manufacturer's manual must be checked.
