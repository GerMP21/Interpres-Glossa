# Design

## Context

The CH347T chooses its interfaces with pins at power-up and changes its USB identifier. The exact identifiers must be confirmed with the acquired unit.

## Goals / Non-Goals

**Goals:**

- Reuse the existing engines without protocol code specific to CH347.

**Non-Goals:**

- Promising 60 MHz before measuring it.

## Decisions

### Table by product and mode

Each USB identifier has its set of interfaces. No probing is used to guess them.

### Maximum speed from the measured range

Allow speeds above the measured one only as `unmeasured`; do not offer them as defaults.

### The serial port does not wait for the flag

It uses the kernel's own driver, so it works with the flag off and shows the bridge that explains how to enable the rest.

### The notice is one more limit

An `experimental` limit says whether the flag or the module is missing. Every client already receives the limits, so the types of the API do not change. Each client shows it before the first use.

## Risks / Trade-offs

- [The driver does not expose a standard parent] → Correct it in the module patches, not with an exception to the access policy.
