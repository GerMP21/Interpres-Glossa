# 0014. `rtl_433` reads the sensors of the radio receiver

- Status: accepted
- Date: 2026-12-26
- Decided by: Germán
- Source: the change `pc-509-radio-sensors`. It adds a program to [0013](0013-a-radio-receiver-is-the-second-exception-to-kernel-access.md). The hardware of that exception stays the same.

## Context

Hundreds of thermometers, weather stations and tires send their values by radio without any protection. Most of their protocols are not published, and the program that knows them, `rtl_433`, is GPL.

## Decision

`rtl_433` runs as a separate program, with the limits of 0013, and also without its configuration files, which can send what it hears to other computers. The flag `radio_sensors` turns it on, and it is off by default.

The daemon, and not the client, decides what leaves it:

- What has no known measurement, such as a remote control, is only counted. Neither its code nor its identifier is shown.
- What nobody chose is shown to whoever uses the receiver, and is never written nor sent to another computer.

## Consequences

- We write no decoder for these sensors, and never read the code of that program to write one.
- The scale of each value is the one of that program. The report says that nobody compared it with an instrument.
- Its output is not a promised interface, so only known fields are read, and the rest is discarded and counted.
