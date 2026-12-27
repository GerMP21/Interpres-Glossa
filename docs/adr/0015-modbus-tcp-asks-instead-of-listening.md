<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# 0015. Modbus over the network asks instead of listening first

- Status: accepted
- Date: 2026-12-26
- Decided by: Germán
- Source: the change `pc-510-modbus-tcp-read`. It completes [0010](0010-modbus-reading-is-allowed-with-limits.md), which stays as it is for serial lines.

## Context

On a serial line two masters that speak at once spoil the messages of each other, so Interpres listens before it asks. On a network, TCP keeps each conversation apart, and a computer does not hear the ones of others. There is nothing to listen to.

Other dangers stay. A device can accept so few connections that ours takes the place of the control system. Our requests can delay the others. And a gateway can pass them to a serial line that has another master.

## Decision

Over the network, Interpres reads without listening first. For each address, port and unit it asks for the user's password, and says that reading transmits and that it cannot know who else uses the device. A unit other than 255 adds the warning about gateways.

It sends functions 01 to 04 only, one request at a time, at least 100 ms apart, and the same registers at most once per second. It never repeats a request, and closes the connection after any failure. It does not search for devices.

## Consequences

- Whoever uses it must know who else reads the device. The program cannot find out.
- Nothing proves who answered: Modbus TCP has neither identity nor protection.
- A serial line cannot skip the listening because of this.
