<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Interpres and Glossa

A protocol tool for technicians. A Linux computer talks to I2C, SPI, UART, GPIO, CAN, Modbus, Bluetooth Low Energy and network devices, through USB adapters that you can buy anywhere.

- **Interpres** is the service that uses the hardware and applies every safety rule.
- **Glossa** is the application with windows.
- **`interpres-cli`** is the same for terminals, SSH and scripts.

## Where to start

1. [Safety with machinery](safety.md), if you will work on anything with an owner or that moves.
2. [Installation on a PC](installation-pc.md).
3. [Bridges](bridges.md): which adapter you need.
4. [Your first I2C scan](glossa.md#first-steps), or the page of your protocol.

## What this version is

- **No bridge has been accepted on our bench yet.** Everything was tested with simulated devices, and some of it with the kernel's own drivers in a virtual machine. Each page says `unmeasured` where nobody measured.
- A result is what was observed. "No response observed" does not mean that a device is broken.
- The names Interpres and Glossa are provisional.

## License

This manual and the programs are under MIT or Apache-2.0, at your choice. The [session format](session-format/README.md) is under CC-BY-4.0, so that anybody can write a program that reads it, and the kernel modules for the CH347 are under GPL-2.0-only.

To capture with a logic analyzer, Interpres runs `sigrok-cli`. **It is a separate program**, of another project and under the GPL. You install it yourself, and everything else works without it.
