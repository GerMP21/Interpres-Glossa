<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# With only a USB cable

**A cable alone gives no I2C, SPI, GPIO or CAN.** A USB port does not speak them. What it can give is a **serial console**, if the board that you connect has a USB chip that Interpres knows.

```text
computer ---USB cable---> [ USB chip | the board ]
                              |
                              +-- its serial console
```

Everything of [with nothing connected](with-nothing-connected.md) also works.

## Which boards work

The chip next to the USB connector decides it:

| Model | Where it usually is |
|---|---|
| CP210x serial | Many boards with an ESP32 or ESP8266 |
| CH340 serial | Cheap boards, and many copies of Arduino |
| FTDI serial | Older Arduino boards, development boards, and USB to serial cables |
| MaxLinear serial | Industrial converters |

Brands change the chip without notice, so check yours.

## Which ones do not appear

- **An original Arduino Uno**, whose USB chip is of Arduino itself.
- **Boards where the microcontroller has the USB**, such as a Raspberry Pi Pico with its own program, or an ESP32-S3 or ESP32-C3 connected by its own USB port. Some of these have a second connector with a chip of the table: use that one. A Pico can also become an [adapter](with-a-raspberry-pi-pico.md), with a certain firmware.
- **A phone, a printer, a disk or a camera.** They do not have a serial console on USB.

Interpres ignores what it does not know, on purpose: that is how it never touches something internal. It says `No bridges connected`, and breaks nothing.

## Find out which chip yours has

```bash
lsusb
```

Do it with the board disconnected and then connected. The line that appears has two numbers, such as `10c4:ea60`. Look for them in the [table of bridges](../bridges.md). `interpres-cli bridges` also lists it, if it is known.

If nothing new appears, the cable may only have the wires that charge. It is very common. Try another one.

## What you can do

- [Read the console](read-a-serial-console.md) while the board starts, and find its speed.
- Send commands to it. That asks for the voltage, because the program cannot see that you use only a cable. Say the one of the logic of the board, which is usually 3.3 V for an ESP32.
- Record it, and [deliver a report](deliver-a-report.md).

**Opening the port can restart the board.** Many of them join a line of the port to their reset. [Why it happens](../protocols/uart.md#dtr-and-rts).

## When you need more

To read a sensor, copy a memory or listen to a machine, you need an adapter. A [Raspberry Pi Pico H](with-a-raspberry-pi-pico.md) is the one to start with, and [what to buy](what-to-buy.md) has the others.
