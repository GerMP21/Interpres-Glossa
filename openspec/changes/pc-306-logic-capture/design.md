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

A failure in USB or firmware does not crash Interpres. The specification says that Interpres uses `libsigrok`; linking it was rejected because it lacks a maintained Rust binding. Since `pc-217` its license does not allow it either: `libsigrok` is GPL and Interpres is MIT OR Apache-2.0, so sigrok stays a separate program that the user installs.

It runs without the ambient capability of the daemon and with an empty environment, and it is killed and waited for on every way out. Only version 0.7 was tested, so others are refused.

### The daemon writes the `.sr`

`sigrok-cli` 0.7.2 was tried with its demo driver. It ends with 0 even if it writes no file, accepts an impossible rate in silence, and leaves nothing usable if it is killed. So it sends raw samples through a pipe, and Interpres counts them, writes the file and opens it again to check it. Each part of the file is whole as soon as it is written: after a crash, the next start finishes the file with what reached the disk and records `capture_cut`.

The writer and the reader are our own small module in `interpres-common`, with `flate2` and its Rust backend. The reader has limits, since pc-307 also opens files of others.

### The rate is checked before

`--show` gives the channels and rates of the connected analyzer, and the request is checked against them.

### A bus that survives the firmware

The analyzer leaves USB and returns with another identifier when it receives its firmware. While a request uses it, its bus stays in the list, and its identifier comes from the port. `04b4:8613`, the empty chip, is not accepted because many other boards have it.

### No permission to write

An analyzer only listens, so it needs a declared voltage and no confirmation.

### Arguments built from closed types

No shell is used and no user text reaches the options.

### Demo driver for tests

sigrok generates signals without hardware, covering capture and file. It runs in the test container. On the host, a small program answers like `sigrok-cli` and also fails like it.

## Risks / Trade-offs

- [`sigrok-cli` output is not a stable API] → Pin the tested version range and check the resulting file, not only its text.
- [Clones damaged above 5 V] → Document the electrical limit and ask for the voltage before capturing.
