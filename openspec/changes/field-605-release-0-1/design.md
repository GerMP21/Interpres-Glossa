# Design

## Context

`pc-905` leaves a candidate for the PC. Selling a prepared phone is another business step with its own legal questions, and version 0.1 does not need it.

## Goals / Non-Goals

**Goals:**

- Each claim in the notes leads to a result that was saved.

**Non-Goals:**

- Selling phones, opening a store or promising support periods.

## Decisions

### Same source for both platforms

The PC and phone packages come from one tag.

### The lawyer's answers come before publishing, not before finishing

The version can be finished and used by Germán while the names wait.

### What is optional is named

NFC, infrared and CH341A appear as included or as not included, never as pending without a word.

## Risks / Trade-offs

- [A late correction invalidates earlier tests] → Any change after the run repeats the safety tests and the affected bench.
