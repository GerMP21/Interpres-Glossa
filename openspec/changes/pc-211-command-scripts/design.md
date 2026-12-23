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

## Risks / Trade-offs

- [Running someone else's script] → Show the operation summary and require confirmation for writes.
