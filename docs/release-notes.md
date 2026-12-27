<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Release notes

## 0.1.0-rc.1 (draft, not released)

The first candidate for PC. **It has not been accepted: no bridge has been used on our bench.** Everything below was tested with simulated devices, and part of it with the kernel's own drivers in a virtual machine.

### What it does

- I2C: scan, reads, confirmed writes, and values with units of the BME280, INA219, ADS1115, SHT31 and DS3231.
- GPIO of the MCP2221 and CP2112, and analog inputs of the MCP2221.
- [Sensors of 4 to 20 mA](protocols/current-loop.md) over a resistor, with the state of the loop.
- Serial ports: listen, find the speed, and confirmed sending.
- CAN, J1939 and ISOBUS: **only listening**, with faults, parameters and who answers.
- Modbus RTU: listening, and guarded reading with the functions 01 to 04. It cannot write.
- Modbus TCP: reading with the same functions, confirmed for each device, and off by default.
- SPI transfers and verified copies of flash memories. It cannot erase or program them.
- Logic analyzers with an FX2, through `sigrok-cli`, with decoding of I2C, SPI and UART.
- Bluetooth Low Energy, WiFi, UDP and TCP.
- The spectrum and the known sensors that an RTL-SDR receives, both off by default. It never transmits.
- Infrared codes of remote controls, off by default and never tried with a real transceiver.
- Sessions in open formats, a report for clients, scripts, and remote viewing without any control.

### Measurements

None. Every speed and accuracy says `unmeasured` until the bench gives a file with the result.

### Known limits

- The CH347 is experimental, and its kernel modules were never used with a bridge.
- Some CH341A programmers drive 5 V, so their signals must be measured first.
- No isolated adapter has been accepted for machinery.
- CAN FD, OBD-II and BACnet are not supported.
- The names of the project are provisional.

### Corrected before this version

- CAN and UDP said that nothing was lost when the last messages of a burst were. The losses are now counted.
- With the CP210x, CH340 and MaxLinear serial cables, 0 reception errors meant that nobody counted them, and it was taken as a proof of the speed. Now they are unavailable. The same goes for the MCP2221, CH343 and CH347, until the bench confirms them.
