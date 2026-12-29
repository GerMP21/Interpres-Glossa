<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# What it is

A tool to find out what an electronic circuit, a machine or a device is saying, from a Linux laptop.

You connect a small USB adapter between the computer and the circuit. Interpres reads the sensor, the serial console, the CAN bus or the Modbus network, shows it with names and units where it knows them, and records everything. With that recording you can write a report for a client.

**Nothing has been accepted on real hardware yet.** Read [what was tested](what-was-tested.md) before you rely on it.

## The three programs

| Program | What it is for |
|---|---|
| **Interpres** | The service that uses the hardware. It applies every safety rule, and works without a window. |
| **Glossa** | The application with windows. It is the main way to use the tool. |
| **`interpres-cli`** | The same for terminals, SSH and scripts. |

Glossa and `interpres-cli` ask Interpres for everything. [The parts](the-parts.md) explains why.

## Who it is for

- Technicians who diagnose boards, machinery, industrial networks or sensors.
- Whoever repairs or designs electronics and needs to see a bus.
- Whoever has to show later what was seen and what was done.

You should know how to use a multimeter. The tool cannot measure the voltage of your circuit before you connect it, and a wrong one destroys things.

## What makes it different

- **It uses normal USB adapters**, and the drivers that Linux already has. There is no special board to buy: to start, we propose a common [Raspberry Pi Pico H](with-a-raspberry-pi-pico.md).
- **It listens before it speaks.** On CAN it can only listen. On Modbus it can listen and read, never write.
- **It records before it writes.** If a write cannot be recorded, it is not done.
- **It says what it does not know.** Lost data is counted, incomplete data gives no values, and a speed that nobody measured says `unmeasured`.
- **It works without the Internet**, sends no statistics and has no accounts.

## Next

- [First ten minutes](first-ten-minutes.md), also without any adapter.
- [What it can do](what-it-can-do.md) and [what it cannot do](what-it-cannot-do.md).
- What works [with nothing connected](with-nothing-connected.md), [with a Raspberry Pi Pico H](with-a-raspberry-pi-pico.md), [with a USB cable](with-a-usb-cable.md) and [with each adapter](with-each-adapter.md).
