# Design

## Context

RTU separates frames by silences, but USB adapters group bytes and erase those times. Requests and responses with the same function can look alike.

## Goals / Non-Goals

**Goals:**

- Decode reliably even when timing is not.

**Non-Goals:**

- Sending requests.

## Decisions

### Split by structure and CRC

Try the possible lengths for each function and accept the CRC. Timing is used only as a hint.

### Port opened without write permission

The passive path opens the tty read-only, so a mistake elsewhere cannot send data.

## Risks / Trade-offs

- [A random CRC match] → Require consistent length, function and context, and mark isolated cases as ambiguous.
- [The adapter activates its transmitter on opening] → Check each recommended adapter with the analyzer on the bench.
