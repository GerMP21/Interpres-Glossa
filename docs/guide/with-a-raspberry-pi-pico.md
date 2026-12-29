<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# With only a Raspberry Pi Pico H

**This is the way to get started that we propose.** One cheap board, with a [firmware](https://github.com/GerMP21/pico-io-bridge), gives almost everything that a circuit of 3.3 V needs: I2C, SPI, four serial ports, GPIO, analog inputs, PWM, 1-Wire and a logic analyzer of 16 channels.

```text
computer ---USB cable---> [ Pico H with the firmware ] ---wires---> your circuit of 3.3 V
```

> **It is experimental, and off until you turn it on. Nobody has used a real one with Interpres yet:** it was tested with an emulator of the board. Compare its results with another tool before you rely on them.

Everything of [with nothing connected](with-nothing-connected.md) also works.

## What you need

- A **Raspberry Pi Pico H**. It is the Pico with the pins already soldered, so wires connect without tools. A Pico without pins is the same, once you solder them. **Not a Pico 2**, which has another chip.
- A USB cable **with data**. Many only charge.
- Some wires with a female connector at each end.
- A multimeter, before you connect a circuit.

## Prepare it once

[Prepare the board](../pico.md#prepare-it) has the steps: the firmware in the Pico, its rule and its module in the computer, and `pico = true` in Interpres.

**There is no firmware to download as a release yet.** Its project says [how to build it, or where to take the last one that was compiled](https://github.com/GerMP21/pico-io-bridge#download).

Then `interpres-cli bridges` shows the board with a name such as `pico-e660`. Use the one of yours in the commands of this page.

| Without the kernel module | With it |
|---|---|
| Serial ports and the logic analyzer | Everything. PWM also needs Linux 6.17 or later |

## With the board alone

Turn on its own LED for two seconds:

```bash
interpres-cli gpio set pico-e660/gpio 25 high --voltage 3.3 --hold 2
```

It asks for your password, because it is an output. `3.3` is the voltage of the board, and the only one that it accepts.

## With one wire

Each row joins two pins of the board, so you learn how each bus works without risking a circuit. The numbers are the ones of `GP0` to `GP28`: see [the pins](../pico.md#pins).

| Join | Command | It shows |
|---|---|---|
| GP0 and GP1 | `interpres-cli uart send pico-e660/uart1 hello --baud 9600 --voltage 3.3` | `hello`, which left by one pin and came back by the other |
| GP16 and GP19 | `interpres-cli spi transfer pico-e660/spi 0x00 0x55 0xfe --voltage 3.3` | The same bytes |
| GP26 and 3V3 (OUT) | `interpres-cli adc read pico-e660/adc 0` | Almost 3.3 V |

**Never join VBUS or VSYS to another pin:** they have 5 V, and destroy the board.

This one counts the pulses of a signal that the board makes itself. Join GP2 and GP6, and use two terminals:

```bash
interpres-cli pwm set pico-e660/pwm 0 --frequency 50 --duty 50 --voltage 3.3 --hold 20
interpres-cli gpio watch pico-e660/gpio 6 --seconds 2
```

The first one says what it will do, and asks before it starts. The second one should see about 100 edges that rise and 100 that fall: 50 pulses each second, during 2 seconds. That is a calculation, because the emulator does not join these pins.

## See a signal

The logic analyzer looks at GP0 to GP15 also while other buses use them. It needs [`sigrok-cli`](../installation-pc.md#optional-programs). After the first row of the table, start this, and send `hello` again from another terminal:

```bash
interpres-cli logic capture pico-e660/logic --voltage 3.3 --rate 1M --samples 10000 --channels 0 --trigger 0=low
```

It waits until the line goes down, which is how a serial byte starts. Open the capture in Glossa, press **Decode**, and choose UART at 9600 to see each letter. [Look at a signal](look-at-a-signal.md) has more.

## With something else

| Add | To |
|---|---|
| A sensor of 3.3 V with I2C, and two resistors of 4.7 kΩ if its module has none | [Find it and read it](find-an-i2c-sensor.md) |
| A DS18B20 and a resistor of 4.7 kΩ | [Read a temperature](read-a-thermometer.md) |
| A servo with its own supply, or an LED with its resistor | [Move it or dim it](../protocols/pwm.md) |
| A board with a serial console of 3.3 V | [Read what it says when it starts](read-a-serial-console.md) |
| A flash memory of 3.3 V | [Copy it, and check the copy](copy-a-flash-memory.md) |
| Any digital signal of 3.3 V | [Capture and decode it](look-at-a-signal.md) |

Everything is recorded, and you can [make a report](deliver-a-report.md) of it.

## What it is not for

- **Circuits of 5 V or more.** They destroy it, and nothing in the board or the program can avoid it. Measure first.
- **RS-232, RS-485 or CAN.** They need other adapters. It cannot listen to CAN.
- **Machines and industrial networks.** It has no isolation. Read [Safety with machinery](../safety.md).
- **Something that is dangerous if it stays on.** An output can [stay on while the computer sleeps](../pico.md#when-the-computer-sleeps).

[What to buy](what-to-buy.md) has an adapter for each of the others.
