<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Release notes

## 0.1.0-rc.1 (draft, not released)

The first candidate for PC. **It has not been accepted: no bridge has been used on our bench.** Everything below was tested with simulated devices, and part of it with the kernel's own drivers in a virtual machine.

### What it does

- I2C: scan, reads, confirmed writes, and values of the BME280 with units.
- GPIO and analog inputs of the MCP2221 and CP2112.
- Serial ports: listen, find the speed, and confirmed sending.
- CAN, J1939 and ISOBUS: **only listening**, with faults, parameters and who answers.
- Modbus RTU: listening, and guarded reading with the functions 01 to 04. It cannot write.
- SPI transfers and verified copies of flash memories. It cannot erase or program them.
- Logic analyzers with an FX2, through `sigrok-cli`, with decoding of I2C, SPI and UART.
- Bluetooth Low Energy, WiFi, UDP and TCP.
- Infrared codes of remote controls, off by default and never tried with a real transceiver.
- Sessions in open formats, a report for clients, scripts, and remote viewing without any control.

### Measurements

None. Every speed and accuracy says `unmeasured` until the bench gives a file with the result.

### Known limits

- The CH347 is experimental, and its kernel modules were never used with a bridge.
- Some CH341A programmers drive 5 V, so their signals must be measured first.
- No isolated adapter has been accepted for machinery.
- CAN FD, OBD-II, BACnet and Modbus TCP are not supported.
- The names of the project are provisional.

### Corrected before this version

- CAN and UDP said that nothing was lost when the last messages of a burst were. The losses are now counted.
