<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Bridges

Interpres only uses the USB bridges in this table. It ignores any other device, and never touches the internal buses of the computer.

| Model | USB identifiers | Buses |
|---|---|---|
| MCP2221 | 04d8:00dd | i2c, gpio, adc, uart |
| CP2112 | 10c4:ea90 | i2c, gpio |
| FTDI serial | 0403:6001, 0403:6010, 0403:6011, 0403:6014, 0403:6015 | uart |
| CP210x serial | 10c4:ea60, 10c4:ea61, 10c4:ea63, 10c4:ea70, 10c4:ea71, 10c4:ea7a, 10c4:ea7b | uart |
| CH340 serial | 1a86:5523, 1a86:7522, 1a86:7523, 1a86:55d3 | uart |
| MaxLinear serial | 04e2:1400, 04e2:1401, 04e2:1402, 04e2:1403, 04e2:1410, 04e2:1411, 04e2:1412, 04e2:1414, 04e2:1420, 04e2:1422, 04e2:1424 | uart |
| candleLight CAN | 1d50:606f | can |
| candleLight CAN | 1209:2323 | can |
| CANnectivity CAN | 1209:ca01 | can |

Being listed only means that the bridge is recognized. Each protocol works once its own change is implemented.

## I2C limits

Read in the kernel drivers `hid-mcp2221` and `hid-cp2112`. The last column applies to a write followed by a read without releasing the bus. Sizes are in bytes.

| Model | Clock | Longest write | Longest read | Longest write before a read |
|---|---|---|---|---|
| MCP2221 | 400 kHz | 8192 | 8192 | 8192 |
| CP2112 | 100 kHz | 61 | 512 | 16 |

- The kernel offers no way to change these clocks. **An MCP2221 cannot talk to a device that only supports 100 kHz.**
- A first-revision CP2112 cannot write and then read without releasing the bus.
- The MCP2221 may give its pins to the ADC. In that case they cannot be used as GPIO.

## Speed

Every effective speed is `unmeasured` until our bench measures it.

## Identifiers

A bridge is identified by its model and serial number, such as `mcp2221-0001`. Without a serial number the USB port is used, such as `cp2112-usb1-3`, so moving it to another port changes the identifier. If two connected bridges repeat a serial number, both are combined.

A bus adds its protocol: `cp2112-usb1-3/i2c`. Serial and CAN buses also have a channel number, as in `ftdi-ft1/uart0`.
