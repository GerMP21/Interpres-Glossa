# Design

## Context

The PC runs niri, a tiling compositor that sets window sizes itself, which is useful for testing breakpoints. The phone will use Phosh.

## Goals / Non-Goals

**Goals:**

- One navigation structure for all later screens.

**Non-Goals:**

- Protocol screens, installation packages and GPU measurements on the phone.

## Decisions

### `AdwNavigationSplitView` with breakpoints

It is the standard adaptive pattern. Two separate interfaces were rejected because they would diverge.

### Blueprint for the UI

It is already installed and compiles to standard GTK files at build time.

### Tokio on its own thread

The GTK thread never performs I/O; results reach it through channels.

### English source strings

They serve as the gettext keys, with a Spanish catalog for the user's main audience.

## Risks / Trade-offs

- [Building GTK needs a lot of memory] → Limit jobs and keep Glossa out of the default build.
