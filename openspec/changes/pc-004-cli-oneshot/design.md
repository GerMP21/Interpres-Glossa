# Design

## Context

Types and errors already exist in `interpres-api`; the CLI only translates arguments and results.

## Goals / Non-Goals

**Goals:**

- Output suitable for automated tests from the first use.

**Non-Goals:**

- Interactive mode and Bus Pirate style syntax, which arrive in `pc-014`.

## Decisions

### Derive JSON from the API types

Avoids a second data model. Reference tests pin the schema and expose accidental changes.

### Send status messages to standard error

Standard output stays reserved for results so scripts can pipe it.

## Risks / Trade-offs

- [The executable name will change] → Define it only in `Cargo.toml` and the documentation template.
