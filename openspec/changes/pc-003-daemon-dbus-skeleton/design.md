# Design

## Context

There is no prior code. The final D-Bus name depends on a domain that has not been chosen.

## Goals / Non-Goals

**Goals:**

- A stable contract shared by Glossa, the CLI and the network API.

**Non-Goals:**

- Opening buses, authorizing writes or exposing the API over the network.

## Decisions

### Define the D-Bus name once

`eco.interpres` is provisional, based on the example in the research. Files in `packaging/` are generated from that constant so renaming is a single edit.

### Typed errors in `interpres-api`

Each error carries a stable code, bus, message and suggested action. Free text was rejected because the CLI needs stable exit codes.

### Effective flag means compiled and enabled

Configuration cannot activate code absent from the binary; capabilities distinguish "not compiled" from "off".

## Risks / Trade-offs

- [Renaming D-Bus after publication breaks clients] → Settle the domain before `pc-901`.
