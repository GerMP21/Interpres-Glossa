<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Bridges

Interpres only uses the USB bridges, [logic analyzers](protocols/logic-analyzer.md) and [radio receivers](protocols/radio.md) in this table. It ignores any other device, and never touches the internal buses of the computer.

| Model | USB identifiers | Buses |
|---|---|---|
| MCP2221 | 04d8:00dd | i2c, gpio, adc, uart |
| CP2112 | 10c4:ea90 | i2c, gpio |
| FTDI serial | 0403:6001, 0403:6010, 0403:6011, 0403:6014, 0403:6015 | uart |
| CP210x serial | 10c4:ea60, 10c4:ea61, 10c4:ea63, 10c4:ea70, 10c4:ea71, 10c4:ea7a, 10c4:ea7b | uart |
| CH340 serial | 1a86:5523, 1a86:7522, 1a86:7523, 1a86:55d3 | uart |
| CH341A | 1a86:5512 | spi |
| CH347T mode 1 | 1a86:55db | spi, i2c, gpio, uart |
| CH347T mode 3 | 1a86:55dd | i2c, gpio, uart |
| MaxLinear serial | 04e2:1400, 04e2:1401, 04e2:1402, 04e2:1403, 04e2:1410, 04e2:1411, 04e2:1412, 04e2:1414, 04e2:1420, 04e2:1422, 04e2:1424 | uart |
| candleLight CAN | 1d50:606f | can |
| candleLight CAN | 1209:2323 | can |
| CANnectivity CAN | 1209:ca01 | can |
| FX2 logic analyzer | 0925:3881 | logic |
| FX2 logic analyzer | 08a9:0014 | logic |
| FX2 logic analyzer | 1d50:608c, 1d50:608d | logic |
| eHome infrared | 0471:0815 | ir |
| RTL-SDR | 0bda:2832, 0bda:2838 | radio |

Being listed only means that the bridge is recognized. Each protocol works once its own change is implemented.

## I2C limits

Read in the kernel drivers `hid-mcp2221` and `hid-cp2112`, and in our module (`kernel/ch347`) for the CH347T. The last column applies to a write followed by a read without releasing the bus. Sizes are in bytes.

| Model | Clock | Longest write | Longest read | Longest write before a read |
|---|---|---|---|---|
| MCP2221 | 400 kHz | 8192 | 8192 | 8192 |
| CP2112 | 100 kHz | 61 | 512 | 16 |
| CH347T mode 1 | 100 kHz | 62 | 63 | 62 |
| CH347T mode 3 | 100 kHz | 62 | 63 | 62 |

- The kernel offers no way to change these clocks. **An MCP2221 cannot talk to a device that only supports 100 kHz.**
- A first-revision CP2112 cannot write and then read without releasing the bus.
- The MCP2221 may give its pins to the ADC. In that case they cannot be used as GPIO.

## SPI limits

Read in the kernel driver `spi-ch341` and in our module (`kernel/ch347`). Sizes are in bytes.

| Model | Modes | Clock | Longest transfer without releasing CS |
|---|---|---|---|
| CH341A | only mode 0 | not adjustable | 960 |
| CH347T mode 1 | modes 0, 1, 2, 3 | from 0.46875 MHz to 60 MHz | 4096 |

- **Some CH341A programmers drive 5 V.** [Measure the signals](protocols/spi.md#ch341a) before you connect a chip.
- A CH341A with its jumper for the serial port is another device, and appears as a CH340.

## Other limits

| Model | Limit | Value |
|---|---|---|
| MCP2221 | i2c transfer | one message, or a write followed by a read |
| MCP2221 | gpio and adc | share four pins, and the ones of the ADC are not GPIO |
| MCP2221 | rs485 direction | not controlled; use an adapter that changes it by itself |
| CP2112 | i2c transfer | one message, or a write followed by a read |
| FTDI serial | i2c and spi | none, only its serial ports, also in an FT232H |
| FTDI serial | rs485 direction | not controlled; use an adapter that changes it by itself |
| CP210x serial | rs485 direction | not controlled; use an adapter that changes it by itself |
| CH340 serial | rs485 direction | not controlled; use an adapter that changes it by itself |
| CH341A | spi signals | some programmers drive 5 V, which can destroy a 3.3 V chip; measure them first |
| CH347T mode 1 | i2c transfer | one message, or a write followed by a read |
| CH347T mode 1 | rs485 direction | not controlled; use an adapter that changes it by itself |
| CH347T mode 3 | i2c transfer | one message, or a write followed by a read |
| CH347T mode 3 | spi | not in this mode; mode 1 has it, chosen with pins at power-up |
| CH347T mode 3 | rs485 direction | not controlled; use an adapter that changes it by itself |
| MaxLinear serial | rs485 direction | the driver can control it, but Interpres does not; use an adapter that changes it by itself |
| candleLight CAN | can mode | listen-only, and only if the firmware announces it |
| CANnectivity CAN | can mode | listen-only, and only if the firmware announces it |
| FX2 logic analyzer | logic inputs | a circuit of 3.3 V or 5 V; more than that destroys the analyzer |
| FX2 logic analyzer | logic driver | none in the kernel; sigrok uses its USB directly |
| eHome infrared | ir code | up to 1023 times and 1 s; nobody confirms that a device obeyed |
| RTL-SDR | radio | only receives; its levels are relative and not calibrated |
| RTL-SDR | radio driver | none of the kernel; `rtl_power` or `rtl_433` uses its USB directly |

## CH347

**It is experimental: nobody has used one with Interpres yet.** Its serial port works with a driver of the kernel. Everything else needs two things:

1. The module of this repository, in `kernel/ch347`, which the kernel does not include.
2. `ch347 = true` in `/etc/interpres/flags.toml`, and a restart of the service.

`interpres-cli bridges` and Glossa say which one is missing. Each command warns that the bridge is experimental.

- The CH347T chooses its mode with pins at power-up. Only mode 1 has SPI. Modes 0 and 2 are not recognized.
- The CH347F is not recognized yet. Its identifier has to be confirmed with one.
- Without another request, SPI uses the lowest clock. The highest reliable one is unmeasured, and depends on the wires.
- The clock of I2C is the one of the module, 100 kHz unless somebody changed its parameter `speed`.

## USB power

A short circuit, or a circuit that needs too much, can make a bridge fail or disconnect. Some USB ports notice it and tell the computer. Then Interpres warns with the port, the time and the bridges connected to the same hub, in Glossa, in `interpres-cli status` and in `interpres-cli watch`. The open [session](sessions.md) records it too.

1. Disconnect the circuit from the bridge.
2. Check it for a short circuit, with its power off.
3. Connect the bridge to a hub with its own power supply, or feed the circuit from its own supply, with a common GND.

- **It does not say which device caused it.** Many hubs report for all their ports together.
- **No warning does not mean that the power is enough.** Many hubs report nothing, and a low voltage without overcurrent is never reported.
- Interpres only reads the counter of the kernel. It does not measure the current, turn off ports or close other buses.
- It has not been tested with a real short circuit. Do not cause one to try it.

## Speed

Every effective speed is `unmeasured` until our bench measures it.

## Identifiers

A bridge is identified by its model and serial number, such as `mcp2221-0001`. Without a serial number the USB port is used, such as `cp2112-usb1-3`, so moving it to another port changes the identifier. If two connected bridges repeat a serial number, both are combined.

A bus adds its protocol: `cp2112-usb1-3/i2c`. Serial and CAN buses also have a channel number, as in `ftdi-ft1/uart0`.
