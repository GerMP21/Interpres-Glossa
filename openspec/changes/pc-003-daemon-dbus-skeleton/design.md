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

`eco.interpres` is provisional, based on the example in the research. The zbus macros only accept literals and the files in `packaging/` are static, so each holds a copy and a test fails if any differs from the constant.

### Typed errors in `interpres-api`

Each error carries a stable code, bus, message and suggested action. Free text was rejected because the CLI needs stable exit codes.

### The version has its own method

Clients call `GetApiVersion` before anything else. Its form never changes, so a client can always decode it, even when the rest of the contract is different.

### Effective flag means compiled and enabled

Configuration cannot activate code absent from the binary; capabilities distinguish "not compiled" from "off". The seven flags and defaults come from the PRD. All start as not compiled, and each change that implements a feature adds its Cargo feature.

### No capability until CAN needs it

The unit grants none. `pc-104` adds `CAP_NET_ADMIN`, the only one allowed.

### One object per bus, as API-01 asks

`/eco/interpres` keeps what belongs to the daemon: versions, capabilities, bridges and sessions. Each bus has its object under `/eco/interpres/Bus/`, with `eco.interpres.Bus` and the interface of its protocol. An interface that does not apply is not there, so introspection shows what a bus can do. Until 2026-12-23 a single object took the bus as an argument.

### Capabilities hold everything a client needs to start

They include the bridges, not only the names of the buses, because API-03 asks for the bridge, the voltage and the limits of each one.

## Risks / Trade-offs

- [Renaming D-Bus after publication breaks clients] → Settle the domain before `pc-901`.
