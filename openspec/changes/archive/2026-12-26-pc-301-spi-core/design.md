# Design

## Context

SPI has no acknowledgment: the kernel can report success with no chip connected. There is no software `spidev` emulator.

## Goals / Non-Goals

**Goals:**

- Keep the engine independent of CH347 and CH341A.

**Non-Goals:**

- Interpreting flash commands or supporting dual and quad.

## Decisions

### Simulator behind the same internal interface

It models a loop and a flash memory. It is available only with the `sim` feature.

### Success means "transferred"

Messages do not claim that a chip responded, because SPI cannot know.

### Treat all free transfers as writes

The daemon cannot know what a byte means to an unknown chip.

### `spidev` crate, always in both directions

It only wraps the kernel's `ioctl`s. Every segment has a buffer to send and one to receive, because `spi-ch341` in Linux 7.3 follows a null pointer without one.

### Segments decided by the bridge

Each bridge declares the bytes that its driver moves in one piece. A transfer goes in several segments of one message, which keeps CS active. A transfer beyond the declared maximum is rejected.

### A driver without clock control

Its bridge rejects a requested clock instead of pretending to apply it, and the accepted clock is reported as unknown.

## Risks / Trade-offs

- [`spidev` may silently adjust parameters] → Read the configuration back after applying it and compare.
