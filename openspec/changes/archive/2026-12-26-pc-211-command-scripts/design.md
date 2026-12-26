# Design

## Context

The `pc-014` parser is already pure and reusable.

## Goals / Non-Goals

**Goals:**

- Short files that can be reviewed before running.

**Non-Goals:**

- Variables, loops or a general programming language.

## Decisions

### Interactive syntax plus four directives

`bus`, `wait`, `expect` and `allow-fail`. Anything more complex can use the CLI with `--json` from a regular language.

### Lines sent through the normal API

The daemon does not know about scripts, so they cannot bypass limits or authorization.

### Bus chosen by capability or alias

Avoids storing `/dev/i2c-N`, which changes on reconnect.

### One grammar and one runner

The lines of the interactive mode are in `interpres-proto`, and what runs them is in `interpres-api`. The CLI and Glossa use both, so a line does the same everywhere.

### `reg16:` for 16-bit registers

Two bytes before a read count as a write, because a chip with 8-bit registers would store the second one. Without a way to declare that they are a register, saving such a read from Glossa would turn it into a write.

### What `allow-fail` allows

Only failures of the device. A denied or unrecorded write, a disconnected bridge and a write with an unknown outcome always stop the script.

### Equivalent command in the forms

The forms of I2C and Modbus assemble an operation, so they show its command. The other pages have direct buttons. Names are quoted for the shell, because the serial number of a bridge can be anything.

## Risks / Trade-offs

- [Running someone else's script] → Show the operation summary and require confirmation for writes.
