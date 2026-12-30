<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# With each adapter

**None of them has been used on our bench yet.** This is what the program does with each one, tested with simulated devices. Only the RTL-SDR was also [tried once](what-was-tested.md#the-radio-receiver) with a real one.

| Model | What it gives | Remember |
|---|---|---|
| MCP2221 | [I2C](../protocols/i2c.md), [GPIO](../protocols/gpio.md), [analog inputs](../protocols/adc.md), [serial](../protocols/uart.md) | Its I2C is fixed at 400 kHz, so a chip that only takes 100 kHz does not work |
| CP2112 | [I2C](../protocols/i2c.md), [GPIO](../protocols/gpio.md) | Its I2C is fixed at 100 kHz, and it cannot tell silence from a stuck bus |
| FTDI serial | [Serial](../protocols/uart.md), and [Modbus](../protocols/modbus.md) with RS-485 | They count [reception errors](../protocols/uart.md#reception-errors), which helps to find the speed. Also in an FT232H, whose I2C and SPI are not used |
| CP210x serial | [Serial](../protocols/uart.md), and [Modbus](../protocols/modbus.md) with RS-485 | Its driver does not count reception errors |
| CH340 serial | [Serial](../protocols/uart.md), and [Modbus](../protocols/modbus.md) with RS-485 | The same |
| MaxLinear serial | [Serial](../protocols/uart.md), and [Modbus](../protocols/modbus.md) with RS-485 | The same |
| CH341A | [SPI and flash memories](../protocols/spi.md) | **Some drive 5 V.** [Measure it](../protocols/spi.md#ch341a) without a chip first |
| CH347T mode 1 | SPI, I2C, GPIO and serial | [Experimental](../bridges.md#ch347), off, and needs a kernel module |
| CH347T mode 3 | I2C, GPIO and serial | The same, and without SPI |
| Pico USB I/O Board | A Raspberry Pi Pico with that firmware: I2C, SPI, GPIO, analog inputs, serial, [1-Wire](../protocols/one-wire.md), [PWM](../protocols/pwm.md) and a [logic analyzer](../protocols/logic-analyzer.md#with-a-raspberry-pi-pico) | [Experimental](../pico.md), off, and also needs a kernel module. **Only 3.3 V** |
| candleLight CAN | [CAN](../protocols/can.md), [J1939 and ISOBUS](../protocols/j1939.md), only listening | Off. Its firmware must announce listen-only mode |
| CANnectivity CAN | The same | The same |
| FX2 logic analyzer | [Signals in time](../protocols/logic-analyzer.md) | Needs `sigrok-cli`. Only 3.3 V or 5 V |
| eHome infrared | [Codes of remote controls](../protocols/infrared.md) | Off, and provisional: it may only receive |
| RTL-SDR | [Radio spectrum and sensors](../protocols/radio.md), only receiving | Off. Needs `rtl-sdr`, and `rtl_433` for the sensors, and only one can be connected |

A LoRa board with the Meshtastic firmware uses one of these serial chips. The Heltec WiFi LoRa 32 V3 appears as a CP210x, and gives [LoRa sensors](receive-lora-sensors.md). They are off, and the board can transmit by itself.

The [page of bridges](../bridges.md) has the USB identifiers and every limit.

## Before you connect any of them

1. **Measure the voltage** of the circuit with a multimeter. 5 V can destroy a chip of 3.3 V.
2. **Join the grounds first**, and only one supply.
3. On a machine or an industrial network, **use only an isolated adapter**, and read [Safety with machinery](../safety.md).

## Several at the same time

It is allowed. Each bus works by itself, and if one is stuck the others continue. Only one program can use each bus.

## Another adapter

One that is not in the table is ignored, although Linux has a driver for it. Adding a model needs its identifiers, its limits and a test, so it is a change of the program and not a setting.
