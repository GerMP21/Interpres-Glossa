# Design

## Context

The PRD leaves open whether to design an adapter without logic or to start with purchased cables. As a reference, the CANable Pro had 2.5 kV of isolation. For RS-485, adapters with automatic direction are recommended.

## Goals / Non-Goals

**Goals:**

- Each accepted adapter has a model, a firmware version and evidence.

**Non-Goals:**

- Own board with a microcontroller, certification or work on high voltage.

## Decisions

### Start with purchased isolated adapters

It allows field tests sooner. An own design is another change, if these prove not to be enough. Proposed default, not confirmed by Germán.

### Listen-only is proven for each model and firmware

The announcement of the mode is not enough: PRU-20 is repeated with each one.

### No high voltage test at home

Isolation is taken from the maker's documentation, and only its continuity is checked here. The guide says so.

## Risks / Trade-offs

- [Copies without the isolation that they announce] → Buy from identifiable sellers, open one unit of each model and photograph its isolator.
- [Wrong termination alters the machine's network] → The adapter's 120 ohm resistor must be off or removable, and it is measured before each use.
