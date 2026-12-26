# Design

## Context

Bus Pirate uses 8-bit I2C addresses in its syntax. The PRD example uses 0x50, which is 7-bit. The name is a third-party trademark and may only be cited as a reference.

## Goals / Non-Goals

**Goals:**

- One grammar for the CLI, scripts and Glossa.

**Non-Goals:**

- Full compatibility with another product or using its name in the executable.

## Decisions

### Pure parser in `interpres-proto`

It turns text into a typed transfer without knowing the daemon. `pc-211` scripts reuse it.

### Parse the whole line before operating

An error at the end cannot leave a half-finished transfer.

### Distinguish register selection from writes

Address, one register byte and read counts as a read; any other sequence with data requires authorization. Two bytes before a read are ambiguous: a chip with 8-bit registers would store the second one.

## Risks / Trade-offs

- [Users accustomed to 8-bit addresses] → Messages for values above 0x7F explain the difference and suggest the equivalent.
