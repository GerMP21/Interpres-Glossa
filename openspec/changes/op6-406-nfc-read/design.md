# Design

## Context

The change that turns the chip on in the fork was a draft from 2023, so it may not work. It is optional: version 0.1 does not wait for it.

## Goals / Non-Goals

**Goals:**

- Say exactly what was read and what is protected.

**Non-Goals:**

- Writing or cloning tags, breaking keys or acting as a card.

## Decisions

### Kernel interface first

The kernel's NFC family gives the tag without another service. `neard` is evaluated only if it is not enough, because it would add another owner of the chip.

### No key is tried, not even the default ones

A protected sector is shown as protected. Access cards are not ours.

## Risks / Trade-offs

- [The chip appears but reads nothing] → Close the change as not possible on this phone, with the evidence.
