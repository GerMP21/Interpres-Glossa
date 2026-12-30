# 0016. The LoRa reader is a separate GPL program

- Status: accepted; written on 2026-12-30, and not tried with a real board
- Date: 2026-12-27
- Decided by: Germán
- Source: the change `pc-513-lora-sensors`. It adds an exception to [0012](0012-our-code-is-permissive.md), which stays the same for everything else.

## Context

A LoRa board with the Meshtastic firmware gives over USB what other nodes measure. The definitions of its messages are GPL-3.0, so whatever is made from them is too, and 0012 keeps that out of our code.

## Decision

`helpers/lora-reader` is a program of ours under GPL-3.0-only. It is outside the workspace, with its own `Cargo.lock`, its own package `interpres-lora-reader` and its own check of dependencies.

The daemon starts it and receives JSON lines from it through pipes. It opens the serial port itself and gives it already open, so it is still the only owner of the hardware.

## Consequences

- No code goes from `helpers/` to the rest, nothing is linked to it, and the tests that use its definitions stay inside it.
- The rest works without it, and stays under MIT OR Apache-2.0.
- Whoever sells a closed product can leave this program out, or give it with its source.
- Whether pipes are enough separation is one more question for a lawyer, together with that of `sigrok-cli`.
- The definitions keep only the messages that are read. The program has no message to transmit by radio.
