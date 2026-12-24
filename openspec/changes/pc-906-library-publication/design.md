# Design

## Context

After `pc-213` the decoders have no I/O and use `BTreeMap` instead of hash maps, but they read their tables from TOML and calculate in `f64`. A crate version that was published can be withdrawn from new use, but never deleted.

## Goals / Non-Goals

**Goals:**

- A person who never saw the project decodes a J1939 frame in ten lines.
- A closed program can talk to Interpres with only `interpres-client`.

**Non-Goals:**

- Bindings for other languages, long-term support promises or a commercial license.

## Decisions

### Tables from files behind a feature that is on by default

Firmware can include its table when it compiles and does without TOML and the standard library.

### Own version numbers

Each library follows semantic versioning on its own. The API version stays separate.

### Publishing is a separate step

Confirmed by Germán on 2026-12-23. It waits for the trademark search, the lawyer's answer about J1939 and ISOBUS documents, and Germán's explicit approval.

## Risks / Trade-offs

- [The names must change after the trademark search] → Everything is verified with `cargo publish --dry-run` until then.
