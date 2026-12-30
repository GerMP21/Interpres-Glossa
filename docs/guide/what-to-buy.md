<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# What to buy

**No model has been accepted on our bench yet**, so this says which kinds the program knows, not which ones we recommend. There are no shops or prices here.

## First, look at what you have

[Nothing](with-nothing-connected.md) is enough for WiFi, Bluetooth, the network and old recordings. [A USB cable](with-a-usb-cable.md) is enough for the console of many boards.

## To start

**A [Raspberry Pi Pico H](with-a-raspberry-pi-pico.md)**, some wires and a multimeter. It gives I2C, SPI, serial ports, GPIO, analog inputs, PWM, 1-Wire and a logic analyzer, for circuits of 3.3 V. It is experimental: it needs its firmware and a kernel module, and nobody has used a real one with Interpres yet. If you prefer an adapter that needs nothing installed, the MCP2221 is the next one.

## By what you want to do

| To | Look for | It must |
|---|---|---|
| Start, with sensors and small boards of 3.3 V | A **[Raspberry Pi Pico H](with-a-raspberry-pi-pico.md)** | Not be a Pico 2 |
| The same, without installing a firmware or a module | A module with an **MCP2221** (or MCP2221A) | Be of the voltage of your circuits |
| Use a sensor that only takes 100 kHz | A module with a **CP2112** | The same |
| Measure a current or a small voltage | A module with an **INA219** or an **ADS1115**, besides the MCP2221 | Say which shunt resistor it has. Its [limits](../protocols/i2c.md#a-voltage-with-an-ads1115) are low |
| Measure a sensor of 4 to 20 mA | A resistor of **100 Ω, 1 % or better**, and an **ADS1115**, besides the MCP2221 | Be used [out of service](../protocols/current-loop.md#before-you-connect-it). For equipment in service, an isolated module with Modbus |
| Know a temperature and a humidity | A module with a **BME280** or an **SHT31**, besides the MCP2221 | Say that it is a BME280. Many are a BMP280, without humidity |
| Know a temperature with a long cable | A **DS18B20** of a known seller, with its three wires, a resistor of 4.7 kΩ, and a [Raspberry Pi Pico](../pico.md) | Be used with its supply wire. Many are copies, whose accuracy nobody knows |
| Read consoles of routers and boards | A USB to serial adapter with **FTDI**, **CP210x** or **CH340** | Have 3.3 V signals, not only a 3.3 V supply. To find an unknown speed, FTDI is better, because it counts errors. |
| Read a scale or an old PLC | A USB to **RS-232** adapter with one of those chips | Be RS-232. A TTL one is destroyed |
| Listen to Modbus | A USB to **RS-485** adapter with one of those chips | Be isolated, and change the direction by itself |
| Listen to a machine | A USB to CAN adapter with **candleLight** or **CANnectivity** firmware | Be isolated, have listen-only mode, and a termination that can be off |
| Copy a flash memory | A programmer with a **CH341A**, and a clip | Not drive 5 V. Many do: [measure it](../protocols/spi.md#ch341a) |
| See signals in time | An analyzer of 8 channels with an **FX2**. To wait for some levels, a [Raspberry Pi Pico](../pico.md) | Receive only 3.3 V or 5 V, and only 3.3 V the Pico |
| See which radio frequencies are in use, or read wireless sensors | A receiver with an **RTL2832U** (RTL-SDR), and an antenna for those frequencies | Never be connected to a transmitter |
| Read a sensor that is some kilometers away | Two LoRa boards that [Meshtastic](https://meshtastic.org) supports, such as the **Heltec WiFi LoRa 32 V3**, and a sensor that it knows | Be of the frequencies that your country allows, and **come with an antenna for them** |

[Adapters for the field](../field/adapters.md) has the candidates for machinery, and the test that they still have to pass.

## Always

- **A multimeter.** Without one, do not connect anything.
- **A USB hub with its own supply**, if the circuit takes its power from the computer.
- **Short wires.** Long ones make I2C and SPI fail.

## What to avoid

| | Why |
|---|---|
| An adapter without isolation, for machines or industrial networks | A difference between grounds can destroy the computer and the machine |
| A CH347 as your only adapter | It is experimental, and needs a kernel module |
| Only a [Raspberry Pi Pico](../pico.md) for a paid job | It is experimental too. Take another tool to compare |
| An infrared receiver because of this manual | The only one in the table [may not send](../protocols/infrared.md) |
| An FT232H for I2C or SPI | Only its serial port is used |
| An ELM327 or another OBD-II reader | It works by sending requests, which this tool never does |

How fast or exact each model is with Interpres is `unmeasured`.
