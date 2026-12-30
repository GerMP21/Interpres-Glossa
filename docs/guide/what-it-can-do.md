<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# What it can do

| You want to | It can | It needs |
|---|---|---|
| Know which I2C chips a board has | [Scan the bus, read and write registers](../protocols/i2c.md) | A bridge with I2C |
| Read a BME280 or SHT31 sensor | [Show temperature, humidity and, with the first one, pressure](../chip-profiles.md) | A bridge with I2C |
| Move a servo or dim an LED on the workbench | [Make a PWM signal](../protocols/pwm.md) | A [Raspberry Pi Pico](../pico.md), and Linux 6.17 or later |
| Know a temperature with a DS18B20 | [Find it and measure](read-a-thermometer.md) | A [Raspberry Pi Pico](../pico.md) and a resistor |
| Know the current of a circuit, or a small voltage | [Read an INA219 or an ADS1115](../protocols/i2c.md#a-current-with-an-ina219) with units | A bridge with I2C, and the module |
| See whether the clock of a board works | [Read a DS3231](../chip-profiles.md) and compare it with the computer | A bridge with I2C |
| See what a router or a board says when it starts | [Listen to a serial port, and find its speed](../protocols/uart.md) | A serial adapter, or [only a cable](with-a-usb-cable.md) |
| Type in that console | [Send text or bytes](../protocols/uart.md#send) | The same |
| Keep a copy of a flash memory | [Read it twice and compare](../protocols/spi.md#copy-a-flash-memory) | An SPI programmer and a clip |
| Turn on a relay, or read a button | [Use GPIO lines](../protocols/gpio.md) | A bridge with GPIO |
| See every change of a digital signal | [Watch its edges](../protocols/gpio.md#watch-every-edge) | A [Raspberry Pi Pico](../pico.md) |
| Measure a small voltage | [Read an analog input](../protocols/adc.md) | An MCP2221, or a [Raspberry Pi Pico](../pico.md) |
| Know whether a sensor of 4 to 20 mA, its cable or the PLC is wrong | [Measure its current](../protocols/current-loop.md) and what it means | An MCP2221, alone or with an ADS1115, a resistor, and a loop that can be stopped |
| Know the faults of a machine | [Listen to CAN and J1939](../protocols/j1939.md) | An isolated CAN adapter |
| Know who is on an ISOBUS and who does not answer | [List what was heard](../protocols/j1939.md#who-is-on-the-isobus) | The same |
| Know what a PLC asks and who answers | [Listen to Modbus RTU](../protocols/modbus.md#listen) | An isolated RS-485 adapter |
| Read the registers of a Modbus device | [Ask for them, with precautions](../protocols/modbus.md#read) | The same |
| Read a PLC, a meter or an inverter that is on the network | [Ask for its registers with Modbus TCP](../protocols/modbus.md#read-over-the-network) | The network |
| See a signal in time | [Capture it and decode I2C, SPI or UART](../protocols/logic-analyzer.md) | An FX2 logic analyzer, or a [Raspberry Pi Pico](../pico.md), which can also wait for some levels |
| Know whether a remote control transmits, or what interferes | [Measure the levels of a range of frequencies](../protocols/radio.md) | An RTL-SDR receiver |
| Read a wireless thermometer, a weather station or a tire | [Show the sensors of 433 or 915 MHz, and keep the ones that you choose](read-radio-sensors.md) | An RTL-SDR receiver |
| Know what a sensor measures some kilometers away | [Receive the nodes of a Meshtastic mesh, and keep the ones that you choose](receive-lora-sensors.md) | Two LoRa boards with that firmware and their antennas |
| Read a Bluetooth sensor | [Find it, read it and receive notifications](../protocols/ble.md) | The Bluetooth of the computer |
| Know which WiFi networks reach a place | [List them and follow a signal](../protocols/wifi.md) | The WiFi of the computer |
| Talk with a board of the network | [Exchange UDP and TCP messages](../protocols/network.md) | The network |
| Repeat the code of a remote control | [Record it and send it](../protocols/infrared.md) | An infrared transceiver |

Of these, **CAN, Modbus, infrared, the radio receiver, the LoRa boards, and the CH347 and Raspberry Pi Pico adapters are off** in a new installation. [Turn on](../installation-pc.md#turn-on-what-is-off) the ones that you need.

## With what you obtained

- **Record it:** every operation goes to a [session](what-is-recorded.md), in open files.
- **Report it:** one HTML file for a client, [without any diagnosis](deliver-a-report.md).
- **Prove that it did not change:** a session is exported with the SHA-256 of each file.
- **Repeat it:** a [script](../scripts.md) does the same check on ten boards.
- **Show it live:** somebody in another computer can [look, and operate nothing](guide-somebody-remotely.md).
- **Use it in other programs:** `--json` in every command, a [D-Bus API](../api.md) and a [published format](../session-format/README.md).

## How sure is each one

All of it was tested with simulated devices, and **none of it on our bench with real equipment**. Only the radio spectrum was also tried once with a real receiver. [What was tested](what-was-tested.md) goes one by one.
