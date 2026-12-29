<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# PWM

Interpres makes signals that repeat: a pulse of a chosen length, again and again. They move a servo on a workbench, dim an LED or give a frequency to an input that counts. It needs a [Raspberry Pi Pico](../pico.md) with its firmware, its kernel module and **Linux 6.17 or later**.

> **No real signal has been made yet.** It was tested with a simulated board, and with the real driver in a virtual machine.

**It is for the workbench, never for a machine.** Something can move when you turn it on. The pin gives 3.3 V and a few milliamperes:

- A **motor** needs a driver. Never connect it to the pin.
- A **servo** needs its own supply, with its GND joined to the one of the board.
- An **LED** needs its resistor.

## The channels

```console
$ interpres-cli pwm show pico-e660/pwm
0  GP2, with the same period as channel 1: off
1  GP3, with the same period as channel 0: off
2  GP10: off
```

Channels 0 and 1 have one counter, so they always have the same period. If one is on, the other one only accepts that period, and Interpres says which channel prevents it. While a channel is in use its pin is not GPIO.

The period goes from 20 ns to 167.11425 ms. The shorter it is, the fewer different pulses fit in it.

## Look before you turn it on

The board cannot make every value. `round` says what it would make, and does not change the pin:

```console
$ interpres-cli pwm round pico-e660/pwm 0 --period 20ms --pulse 1.5ms
The bridge would make 1.49978 ms every 19.99996 ms (50.0001 Hz, 7.4989 %). Its driver says it, and nobody measured it.
```

There are two ways to ask for the same signal: `--period` or `--frequency` in hertz, and `--pulse` or `--duty` in percent. The times need a unit: `ns`, `us`, `ms` or `s`.

## Turn it on

```console
$ interpres-cli pwm set pico-e660/pwm 0 --frequency 50 --duty 7.5 --voltage 3.3
```

Interpres shows the real values and asks. Then it asks for the [confirmation](../security.md) of a write, records it, and starts the signal. The command stays until Ctrl+C, or for the seconds of `--hold`, and then the signal stops. `--yes` accepts the values without the first question. If the board or the service leave meanwhile, the command ends with an error, because there is no signal any more.

## When it stops

The signal belongs to the program that asked for it. It stops, and its pin is an input again, when that program releases it, ends or is killed, and when the service stops. **If the service is killed, Linux stops it.** That is why Interpres does not offer PWM where Linux cannot do it: before 6.17, or with an older module.

> **It goes on while the computer sleeps**, if the USB port keeps its power. Stop the signals before you sleep the computer. To be sure, disconnect the board.

If turning it on fails or its answer does not arrive, Interpres does not try again. It releases the channel, and the session has both things.

## In a script

```text
bus pwm
voltage 3.3
round 0 20ms 1.5ms
set 0 20ms 1.5ms
wait 2s
release
```

The confirmation of the script has the real values of each signal. The signals stop at the end.

## Limits

- The pulse is always at the start of the period, and its polarity cannot be changed.
- The values are the ones that the driver announces. Measure them with a [logic analyzer](logic-analyzer.md) if they matter.
