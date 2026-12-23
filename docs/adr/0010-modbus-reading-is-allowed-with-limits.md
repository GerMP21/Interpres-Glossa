# 0010. Modbus reading is allowed, with limits

- Status: accepted
- Date: 2026-12-23
- Decided by: Germán
- Source: PRD, RF-16, SEG-11 and SEG-12; closes the question left open in [0008](0008-machinery-buses-are-listen-only.md)

## Context

Reading a register sends a request on the network. If another master speaks at the same time, the messages collide and equipment can stop.

## Decision

Interpres can send functions 01 to 04. It first listens for at least 10 seconds without permission to write, and then the user must confirm. It never repeats a request, and stops if something else speaks.

## Consequences

Passive listening is still the first step, and Modbus writes still do not exist in the code. Silence does not prove that there is no other master, so the user must check. The rest of 0008 does not change. See [Modbus RTU](../protocols/modbus.md#read).
