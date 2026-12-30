<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# What was tested

**Nothing has been accepted on real hardware yet.** This page changes when that does.

## How each thing was tested

| | What it means |
|---|---|
| **Simulated** | With devices that are a program. They find mistakes of logic, and say nothing about cables or real chips |
| **Virtual machine** | With the real kernel of Linux and its own simulators. They find mistakes in how the program talks to the system |
| **Bench** | With real adapters and instruments. **None yet** |

## One by one

| Part | Simulated | Virtual machine | Bench |
|---|---|---|---|
| I2C: scan, read, write, BME280 | Yes | Yes | No |
| INA219, ADS1115, SHT31 and DS3231 | Yes, with the examples of their datasheets | No | No |
| GPIO | Yes | Yes | No |
| Edges of GPIO lines | Yes | Yes, with and without losses | No |
| Analog inputs | Yes | No | No |
| Sensors of 4 to 20 mA | Yes, with simulated inputs | No | No |
| Serial ports, and finding the speed | Yes | No | No |
| CAN | Yes | Yes | No |
| J1939 and ISOBUS | Yes, with recordings that we made | No | No |
| Modbus, listening and reading | Yes | No | No |
| Modbus over the network | Yes, with a simulated device | No | No |
| SPI, and copies of memories | Yes | No | No |
| CH347 and its kernel module | Yes | It compiles, loads and installs, without a CH347 | No |
| Raspberry Pi Pico | Yes | Yes, with its real module, and its firmware running on a computer with simulated pins | No |
| Logic analyzer | Yes, with the simulated one of sigrok | No | No |
| Logic analyzer of the Pico, with triggers | Yes | Yes, with the real `sigrok-cli`, and every sample compared | No |
| 1-Wire and DS18B20 | Yes | Yes, with the real interface of the kernel and two simulated thermometers | No |
| PWM | Yes | Yes, with the real interface of the kernel, and what the simulated board said of its pins | No |
| Radio spectrum | Yes | No | No. It was tried once with a generic receiver, see below |
| Radio sensors | Yes | No | No. A real receiver heard none in our place, see below |
| LoRa sensors | Yes, with a simulated board | No | No |
| Bluetooth LE | Yes | Yes | No |
| WiFi, UDP and TCP | Yes. UDP and TCP also between two containers | No | No |
| Infrared | Yes | Yes | No |
| Remote viewing | Yes, between two containers | No | No |
| Installation, permissions and service | Yes | Yes | No |
| Glossa | Yes, with pictures of every page | No | No |
| The phone | It compiles for its processor | Installation, on a virtual computer | No |

## The radio receiver

On 2026-12-26 a generic RTL-SDR with the tuner FC0013 measured 433 to 435 MHz and 902 to 928 MHz through Interpres, for 5 seconds each. It says that the program understands that receiver. It does not say that the levels are right, and nobody has compared them with an instrument.

The same day it listened for radio sensors, 80 seconds at 433.92 MHz and at 915 MHz with several settings, and heard none. So **no real sensor has been read yet**. The reading was tested with a simulated receiver, and with the real `rtl_433` when it is installed.

## What that means for you

- **Speeds and accuracy are `unmeasured`.** Do not sign a value without comparing it with an instrument.
- **An adapter can behave in another way** than its driver and its documents say.
- **The test that proves silence on CAN** with instruments has not been done. The program has no code that sends and confirms the mode, but nobody has seen it with an analyzer.
- **Nobody has used it with a screen reader, or on a phone.**
- No lawyer has reviewed the example texts for clients.

## The evidence

- [The list of requirements](https://github.com/GerMP21/Interpres-Glossa/blob/main/docs/requirements.md), with the test of each one and what is missing.
- [The bench](https://github.com/GerMP21/Interpres-Glossa/blob/main/tests/bench/README.md), with the tests to do and how.

Did you try it with a real adapter? Tell us the model, what you did and what happened, also if it worked.
