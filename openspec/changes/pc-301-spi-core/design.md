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

## Risks / Trade-offs

- [`spidev` may silently adjust parameters] → Read the configuration back after applying it and compare.
