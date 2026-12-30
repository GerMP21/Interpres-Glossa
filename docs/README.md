<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Interpres and Glossa

A protocol tool for technicians. A Linux computer talks to I2C, SPI, UART, GPIO, CAN, Modbus, Bluetooth Low Energy and network devices, through USB adapters that you can buy anywhere.

- **Interpres** is the service that uses the hardware and applies every safety rule.
- **Glossa** is the application with windows.
- **`interpres-cli`** is the same for terminals, SSH and scripts.

> **Nothing has been accepted on real hardware yet.** Everything was tested with simulated devices, and some of it with the kernel's own drivers in a virtual machine. [What was tested](guide/what-was-tested.md) goes one by one.

![A machine with two faults, in Glossa. It is a simulated one](images/sessions-can-faults-1200.png)

## Where to start

| You want to | Read |
|---|---|
| Know what this is | [What it is](guide/what-it-is.md) |
| Know whether it is useful for you | [What it can do](guide/what-it-can-do.md), and [what it cannot do, and why](guide/what-it-cannot-do.md) |
| Get started with one cheap board | [With only a Raspberry Pi Pico H](guide/with-a-raspberry-pi-pico.md) |
| Use what you already have | [With nothing connected](guide/with-nothing-connected.md), or [with only a USB cable](guide/with-a-usb-cable.md) |
| Choose an adapter | [With each adapter](guide/with-each-adapter.md), and [what to buy](guide/what-to-buy.md) |
| Try it | [Installation on a PC](installation-pc.md), and the [first ten minutes](guide/first-ten-minutes.md) |
| Do something specific | The recipes of **How do I**, such as [find an I2C sensor](guide/find-an-i2c-sensor.md) or [read a serial console](guide/read-a-serial-console.md) |
| Understand how it works | [The parts](guide/the-parts.md), and [the path of a write](guide/the-path-of-a-write.md) |
| Solve a problem | [Troubleshooting](guide/troubleshooting.md), and [questions](guide/questions.md) |

**Before you work on anything that moves or that has an owner, read [Safety with machinery](safety.md).**

## What this version is

- Each page says `unmeasured` where nobody measured.
- A result is what was observed. "No response observed" does not mean that a device is broken.
- Nothing is published to download yet. You [compile the packages](installation-pc.md).
- The names Interpres and Glossa are provisional.
- This manual is also the [wiki of the project](https://github.com/GerMP21/Interpres-Glossa/wiki), which is made from it.

## License

This manual and the programs are under MIT or Apache-2.0, at your choice. The [session format](session-format/README.md) is under CC-BY-4.0, so that anybody can write a program that reads it, and the kernel modules for the CH347 are under GPL-2.0-only.

To capture with a logic analyzer, Interpres runs `sigrok-cli`. **It is a separate program**, of another project and under the GPL. You install it yourself, and everything else works without it. The same is true of `rtl-sdr`, for the radio receiver, and `rtl_433`, for the radio sensors.

The reader of the [LoRa boards](protocols/lora.md), `interpres-lora-reader`, is also a separate and optional program. It is ours, under GPL-3.0-only, because the definitions of the messages of Meshtastic are.
