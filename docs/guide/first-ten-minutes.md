<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# First ten minutes

You need a Linux computer with the program [installed](../installation-pc.md). **You need no adapter** until step 5.

## 1. Check that it runs

```console
$ interpres-cli status
Interpres 0.1.0-dev is running (API 1.0)
```

If it does not, see [troubleshooting](troubleshooting.md#the-program).

## 2. See what it has found

```bash
interpres-cli bridges
interpres-cli capabilities
```

The first one lists the USB adapters, or says `No bridges connected`. The second one also says which functions are on and off.

## 3. Read a signal that somebody recorded

The repository has sample recordings. From its root, this decodes a capture of an I2C bus, without any hardware:

```console
$ interpres-cli logic decode tests/data/captures/i2c.sr i2c --scl SCL --sda SDA
0.0000350 s  start, 0x76 write, ack, 0xd0, ack, restart, 0x76 read, ack, 0x60, nack, stop
0.0004975 s  start, 0x42 write, nack NO ANSWER, stop
Problems:
  samples 1175 to 1184: nack NO ANSWER
15 results in 1225 samples at 2 MHz.
```

A master asked the device `0x76` for its register `0xd0`, and it answered `0x60`. Then it asked `0x42`, and nobody answered.

This one shows the faults of a simulated machine:

```console
$ interpres-cli j1939 monitor --file tests/data/machine.log --changes --pgn 65226
    0.400000  00     65226   no active faults
    6.400000  00     65226   1 active fault, amber warning lamp on
    6.400000  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), once
    8.500000  00     65226   2 active faults, red stop lamp on, amber warning lamp on
    8.500000  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), 2 times
    8.500000  00     65226     SPN 100 FMI 1: Engine oil pressure, below normal (most severe), once
```

## 4. Look around you

If the computer has WiFi or Bluetooth:

```bash
interpres-cli wifi scan
interpres-cli ble scan --seconds 10
```

Neither one changes your connection. [With nothing connected](with-nothing-connected.md) has the rest.

## 5. Connect an adapter

With a [Raspberry Pi Pico H](with-a-raspberry-pi-pico.md), which has its own first steps, or [another one](what-to-buy.md), and a sensor of the same voltage:

1. Connect the adapter to the computer. `interpres-cli bridges` lists it with its buses.
2. Follow [Find an I2C sensor](find-an-i2c-sensor.md).

## 6. See what was recorded

```bash
interpres-cli session close
interpres-cli session list
interpres-cli session show
```

Every operation of steps 4 and 5 is there, with its time and its result. Step 3 is not, because it used no equipment. [What is recorded](what-is-recorded.md) says more.

## The same with windows

Open **Glossa**. The adapters are on the left, with **Radios and network** below them.

![The first page of Glossa, with the adapters on the left](../images/sessions-home-1200.png)

If you do not know which adapter you need, press **Choose by protocol**. [The guide of Glossa](../glossa.md) explains each page.
