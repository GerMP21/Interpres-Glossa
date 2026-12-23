# Design

## Context

The analyzer changes its USB identifier after loading its firmware. Many clones use the identifier of another brand's product.

## Goals / Non-Goals

**Goals:**

- Contain sigrok failures outside the daemon process.

**Non-Goals:**

- Analog channels, complex triggers or other analyzer families.

## Decisions

### `sigrok-cli` as a subprocess

A failure in USB or firmware does not crash Interpres. Linking `libsigrok` through FFI was rejected because it lacks a maintained Rust binding.

### Arguments built from closed types

No shell is used and no user text reaches the options.

### Demo driver for tests

sigrok generates signals without hardware, covering capture and file.

## Risks / Trade-offs

- [`sigrok-cli` output is not a stable API] → Pin the tested version range and check the resulting file, not only its text.
- [Clones damaged above 5 V] → Document the electrical limit and ask for the voltage before capturing.
