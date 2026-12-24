# Design

## Context

The bench already runs on the PC with installed packages. On the phone every bridge goes through the powered hub, which shares its USB 2.0 port.

## Goals / Non-Goals

**Goals:**

- The same cases and limits as on the PC, without exceptions for the phone.

**Non-Goals:**

- Real machinery, NFC or infrared, which are optional.

## Decisions

### The bench runs from the PC and operates the phone's CLI by SSH

One script and one report format for both.

### Phone numbers are published apart

A speed measured on the PC is never shown for the phone; until then it is `unmeasured`.

### A failed safety test closes the milestone as failed

As on the PC, there are no waivers.

## Risks / Trade-offs

- [Several bridges exceed the hub] → Record the hub and its supply, and test one bridge at a time first.
