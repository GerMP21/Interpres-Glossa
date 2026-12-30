<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Questions

## Using it

**Can I try it without buying anything?** Yes. See [First ten minutes](first-ten-minutes.md) and [With nothing connected](with-nothing-connected.md).

**Can I use it with only a USB cable?** For the serial console of many boards, yes. For the rest, no. [The detail](with-a-usb-cable.md).

**What do I buy to start?** A [Raspberry Pi Pico H](with-a-raspberry-pi-pico.md). It does the most for its price with circuits of 3.3 V, but it is experimental: nobody has used a real one with Interpres yet.

**Can it break something?** Yes, if you connect a wrong voltage or write what you should not. The program asks and records, but the cables are yours. Listening to a serial port with only GND and RX is the least dangerous.

**Can I use it on a machine now?** We do not recommend it: no isolated adapter has been accepted yet, and the test that proves the silence on CAN has not been done.

**Does it replace the scanner of the brand?** No. It shows what is public or what your manual says, and it only looks. It cannot calibrate, clear faults or program modules.

**Does it work with my car?** It can listen to a CAN bus. It cannot do OBD-II requests, and many cars show little or nothing at their connector without them.

**Can it read a PLC over the network?** Yes, with [Modbus TCP](read-modbus.md#read-a-device-of-the-network). It cannot write to it, and it asks for your password for each device.

**Can it receive my 433 MHz sensors?** Many of them, with an RTL-SDR: [read radio sensors](read-radio-sensors.md). It also hears those of your neighbors, and never keeps them unless you choose them.

**And LoRa?** What the sensors of a Meshtastic mesh measure, with [a board of that kind](receive-lora-sensors.md). Not LoRaWAN nor other devices: of those, the RTL-SDR only [shows that something transmits](look-at-the-radio-spectrum.md), and at which frequency.

**Does Interpres transmit by LoRa?** It never asks the board to. But the board is part of a mesh and [can do it by itself](../protocols/lora.md#your-board-can-transmit).

**Can I connect my handheld radio to it?** Never by cable: a transmitter destroys the receiver. Through the air, from some meters away, the spectrum shows it.

**Does it do what a Bus Pirate does?** It uses a similar [short syntax](../cli-syntax.md) for I2C and SPI, with normal USB adapters instead of a board. It has no relation to that project.

## Privacy and money

**Does it send anything to the Internet?** No. There are no statistics, accounts or cloud.

**What does it cost?** Nothing. It is free software, under MIT or Apache-2.0, at your choice.

**Can I use it for paid work?** Yes. You sign the conclusions, and there is no warranty.

## The project

**Where do I download it?** Nowhere yet. You [compile the packages](../installation-pc.md), with a command that uses Docker.

**Why only Linux?** It uses the drivers of its kernel. Other systems would need others.

**Will it work on a phone?** It is planned for the OnePlus 6 with Linux. It has not been tried on one.

**Will you support my adapter?** Open an issue with its model, its USB identifiers and the driver that Linux uses.

**Why does everything say `unmeasured`?** Because nobody measured it yet, and we prefer to say so.

**Can I help?** Yes. [Contributing](https://github.com/GerMP21/Interpres-Glossa/blob/main/CONTRIBUTING.md) says how. The most useful thing now is somebody who tries an adapter and says exactly what happened.

**Why can I not edit this wiki?** It is generated from the `docs` folder of the repository, where each change is reviewed and checked. Propose it there.
