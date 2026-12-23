# Design

## Context

Screens were tested individually. The real M2 bench needs the hardware from `pc-016`.

## Goals / Non-Goals

**Goals:**

- Close M2 with evidence from simulation and hardware.

**Non-Goals:**

- Smoothness on the OnePlus 6.

## Decisions

### Screenshots in a headless compositor with fixed fonts

Rendering depends on the environment, so reference images are generated and compared in the same container.

### Small tolerance and human review

Changing references requires seeing the difference; they are never updated automatically.

## Risks / Trade-offs

- [GTK4 accessibility tests are limited] → Combine automated name and role checks with a guided review using Orca.
