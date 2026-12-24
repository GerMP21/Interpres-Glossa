# Design

## Context

The daemon already applies limits and permissions. The interface anticipates errors but does not replace those checks.

## Goals / Non-Goals

**Goals:**

- A console other protocols can reuse without copying.

**Non-Goals:**

- Creating profiles from the app.

## Decisions

### Console configured by operation descriptions

Each protocol declares its fields and whether it modifies the bus. The component decides layout and emphasis.

### Forms in code, frames in Blueprint

The frame of each page is a Blueprint template. Forms that depend on data, such as the console and the address map, are made in Rust.

### One chip reader for every client

Reading a known chip moved from the CLI to `interpres-api`, so both clients do exactly the same.

### Hexadecimal entry with its own keypad

It works by touch and avoids switching the phone's text keyboard.

### Authorization stays with polkit

Glossa previews the operation but does not replace system confirmation.

### History shows, and never repeats by itself

Screen 3 of the PRD asks for a history with decoded answers. Choosing an entry only fills in the fields, because repeating a write must be deliberate. It keeps the last 100 entries; the session has them all.

## Risks / Trade-offs

- [112 addresses do not fit at phone width] → Use a scrollable grid with large targets and a filter for present ones.
