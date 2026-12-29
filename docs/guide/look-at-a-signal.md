<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Look at a signal

For questions that an adapter cannot answer: is there a clock, who answers late, which line does not move.

**You need:** a logic analyzer with an FX2 chip, or a [Raspberry Pi Pico](../pico.md), and `sigrok-cli` [installed](../installation-pc.md#optional-programs).

## Connect

1. **Measure first.** An FX2 takes 3.3 V or 5 V, and a Pico only 3.3 V. More destroys it, and maybe the computer. Never connect it to RS-232, RS-485 or CAN.
2. Join GND first, and then one channel to each signal.

## With Glossa

1. Open **Logic analyzer**, and press **Prepare the analyzer**.
2. Choose the rate, the time and the channels, and press **Capture**.
3. Press **Decode**, and say which channel is each line.

![A decoded capture in Glossa](../images/sessions-logic-decoded-1200.png)

## With the terminal

```bash
interpres-cli logic capture fx2-usb1-3/logic --voltage 3.3 --rate 1M --channels D0,D1 --time 2s
```

This decodes a sample of the repository, without an analyzer:

```console
$ interpres-cli logic decode tests/data/captures/uart.sr uart --line TX --baud 9600
0.002083 s  0x62 b
0.003125 s  0x6f o
0.004167 s  0x6f o
0.005208 s  0x74 t
0.006250 s  0x20
0.007292 s  0x6f o
0.008333 s  0x6b k
0.009375 s  0x0d
0.010417 s  0x0a
9 results in 11500 samples at 960 kHz.
```

## When it happens rarely

A Pico can wait for some levels before it captures, with **Wait for some levels** in Glossa or [`--trigger`](../protocols/logic-analyzer.md#wait-for-some-levels). An FX2 cannot: capture for longer.

## Which rate

Ten times the clock of the signal, or four at least: 1 MHz for I2C of 100 kHz, 2 MHz for a serial port at 115200.

- **INCOMPLETE** means that the computer did not read in time. Use a lower rate, and a port of the computer instead of a hub.
- **NOT RELIABLE** means that the rate was too low. Capture again.

More in [the logic analyzer](../protocols/logic-analyzer.md).
