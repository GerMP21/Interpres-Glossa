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
| CH340 serial | 1a86:5523, 1a86:7522, 1a86:7523 | uart |
| CH340 serial | 1a86:55d3 | uart |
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
| Pico USB I/O Board | 1d50:6170 | i2c, spi, gpio, adc, uart, logic, onewire, pwm |

Being listed only means that the bridge is recognized. Each protocol works once its own change is implemented.

## I2C limits

Read in the kernel drivers `hid-mcp2221` and `hid-cp2112`, in our module (`kernel/ch347`) for the CH347T, and in the [document of the Pico board](https://github.com/GerMP21/pico-io-bridge/blob/main/INTEGRATION.md). The last column applies to a write followed by a read without releasing the bus. Sizes are in bytes.

| Model | Clock | Longest write | Longest read | Longest write before a read |
|---|---|---|---|---|
| MCP2221 | 400 kHz, fixed | 8192 | 8192 | 8192 |
| CP2112 | 100 kHz, fixed | 61 | 512 | 16 |
| CH347T mode 1 | 100 kHz, fixed | 62 | 63 | 62 |
| CH347T mode 3 | 100 kHz, fixed | 62 | 63 | 62 |
| Pico USB I/O Board | from 50 to 1000 kHz, chosen by the administrator | 256 | 256 | 256 |

- The kernel offers no way to change the fixed clocks. **An MCP2221 cannot talk to a device that only supports 100 kHz.**
- A first-revision CP2112 cannot write and then read without releasing the bus.
- The MCP2221 may give its pins to the ADC. In that case they cannot be used as GPIO.

## SPI limits

Read in the kernel driver `spi-ch341`, in our module (`kernel/ch347`) and in the document of the Pico board. Sizes are in bytes.

| Model | Modes | Clock | Longest transfer without releasing CS |
|---|---|---|---|
| CH341A | only mode 0 | not adjustable | 960 |
| CH347T mode 1 | modes 0, 1, 2, 3 | from 0.46875 MHz to 60 MHz | 4096 |
| Pico USB I/O Board | modes 0, 1, 2, 3 | from 0.02 MHz to 50 MHz | 4096 |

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
| Pico USB I/O Board | i2c transfer | one message, or a write followed by a read |
| Pico USB I/O Board | rs485 direction | only with its firmware for RS-485; with this one, use an adapter that changes it by itself |
| Pico USB I/O Board | logic inputs | GP0 to GP15, also while other buses use them; more than 3.3 V destroys the board |
| Pico USB I/O Board | logic driver | the one of its serial port, which sigrok uses |
| Pico USB I/O Board | 1-wire | off until the administrator of the computer turns it on, since its pin is GPIO; the devices need their supply wire |
| Pico USB I/O Board | i2c second bus | only if the administrator turns it on; it takes GP6 and GP7 from GPIO |
| Pico USB I/O Board | spi more chips | only if the administrator turns them on; they take GP20, GP21 and GP22 from GPIO |
| Pico USB I/O Board | gpio inputs | have a pull-down of about 50 kΩ, which loads the circuit |
| Pico USB I/O Board | gpio outputs | stay on while the computer sleeps, if the USB port keeps its power |
| Pico USB I/O Board | pwm signals | only with a kernel and a module that stop the signals when the program ends; they go on while the computer sleeps |

## What can be trusted

These facts decide what Interpres accepts and how it shows a result. They are part of the program and no setting changes them, because a wrong one would give a wrong voltage or hide an error. **"Not known" means that we found no source for it.** [`SOURCES.md`](https://github.com/GerMP21/Interpres-Glossa/blob/main/crates/SOURCES.md) has the source of the others.

| Model | Fact | Value |
|---|---|---|
| MCP2221 | circuit voltage | 3.3 V or 5 V |
| MCP2221 | adc raw values | from 0 to 1023 |
| MCP2221 | gpio edges | not announced. This bridge's driver has no interrupts, so it cannot announce edges |
| MCP2221 | serial errors | not known if they are counted |
| CP2112 | circuit voltage | 3.3 V or 5 V |
| CP2112 | gpio edges | not announced. The CP2112 has no interrupts: its driver reads the lines every few milliseconds, so short pulses would be lost and the times would be wrong |
| FTDI serial | circuit voltage | not known |
| FTDI serial | serial errors | counted |
| CP210x serial | circuit voltage | not known |
| CP210x serial | serial errors | not counted by its driver |
| CH340 serial | circuit voltage | not known |
| CH340 serial | serial errors | not counted by its driver |
| CH340 serial | serial errors | not known if they are counted |
| CH341A | circuit voltage | not known |
| CH347T mode 1 | circuit voltage | not known |
| CH347T mode 1 | gpio edges | not announced. This bridge's driver has no interrupts, so it cannot announce edges |
| CH347T mode 1 | serial errors | not known if they are counted |
| CH347T mode 3 | circuit voltage | not known |
| CH347T mode 3 | gpio edges | not announced. This bridge's driver has no interrupts, so it cannot announce edges |
| CH347T mode 3 | serial errors | not known if they are counted |
| MaxLinear serial | circuit voltage | not known |
| MaxLinear serial | serial errors | not counted by its driver |
| Pico USB I/O Board | circuit voltage | 3.3 V |
| Pico USB I/O Board | adc raw values | from 0 to 4095 |
| Pico USB I/O Board | adc channels | 0 is GP26, 1 is GP27, 2 is GP28 |
| Pico USB I/O Board | gpio edges | announced, in order, and the bridge says when it lost some with the next one that arrives |
| Pico USB I/O Board | gpio kept lines | 4, 5, by the I2C bus |
| Pico USB I/O Board | gpio kept lines | 16, 17, 18, 19, by the SPI bus |
| Pico USB I/O Board | gpio kept lines | 0, 1, 8, 9, 12, 13, 14, 15, by the serial ports |
| Pico USB I/O Board | gpio kept lines | 23, 24, by the Pico itself |
| Pico USB I/O Board | gpio only outputs | 25 |
| Pico USB I/O Board | pwm channels | 0 is GP2, 1 is GP3, 2 is GP10 |
| Pico USB I/O Board | pwm period of the channels | 0 and 1 can only have the same one |
| Pico USB I/O Board | pwm period | from 20 ns to 167114250 ns |
| Pico USB I/O Board | serial errors | counted |
| Pico USB I/O Board | serial slowest speed | 96 baud |
| Pico USB I/O Board | firmware | 0.15 or newer |
| Pico USB I/O Board | kernel driver | i2c only with `pico-i2c` |
| Pico USB I/O Board | kernel driver | spi only with `dln2-spi` |
| Pico USB I/O Board | kernel driver | gpio only with `pico-gpio` |
| Pico USB I/O Board | kernel driver | adc only with `pico-adc` |
| Pico USB I/O Board | kernel driver | onewire only with `pico-gpio` |
| Pico USB I/O Board | kernel driver | pwm only with `pico-gpio` |

- **Circuit voltage.** A voltage that is not in the list is refused. Where it is not known, Interpres accepts 3.3 V and 5 V with a warning, because it depends on the board: check it. The MCP2221 works with the voltage that its board gives it, so measure that too.
- **Serial errors.** Many drivers answer that there were 0 errors without counting them. Interpres only says that there were none with a bridge that counts them. The CH340 with the identifier `1a86:55d3` is a CH343, which uses another driver.
- A bridge can also need certain drivers of the kernel, a minimum version of its firmware, or some GPIO lines for itself. Of this table, only the [Pico](pico.md) does.

## CH347

**It is experimental: nobody has used one with Interpres yet.** Its serial port works with a driver of the kernel. Everything else needs two things:

1. The module of this repository, in `kernel/ch347`, which the kernel does not include.
2. `ch347 = true` in `/etc/interpres/flags.toml`, and a restart of the service.

`interpres-cli bridges` and Glossa say which one is missing. Each command warns that the bridge is experimental.

- The CH347T chooses its mode with pins at power-up. Only mode 1 has SPI. Modes 0 and 2 are not recognized.
- The CH347F is not recognized yet. Its identifier has to be confirmed with one.
- Without another request, SPI uses the lowest clock. The highest reliable one is unmeasured, and depends on the wires.
- The clock of I2C is the one of the module, 100 kHz unless somebody changed its parameter `speed`.

## Raspberry Pi Pico

**It is experimental, and off until you turn it on.** It needs a firmware and a module of the kernel that are not part of Interpres. [Its page](pico.md) says how to prepare it, its pins and its limits.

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
