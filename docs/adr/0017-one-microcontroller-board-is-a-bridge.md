# 0017. One microcontroller board is a bridge

- Status: accepted
- Date: 2026-12-28
- Decided by: Germán
- Source: the change `pc-515-pico-bridge`. It extends [0005](0005-usb-bridges-supported-in-the-mvp.md), whose bridges stay.

## Context

Interpres works with USB bridges that already exist, and the project makes no board of its own. A Raspberry Pi Pico with the firmware [Pico USB I/O Board](https://github.com/GerMP21/pico-usb-io-board) gives I2C, SPI, GPIO, analog inputs and four serial ports through drivers of the kernel, and costs less than any other adapter with SPI. Germán maintains that firmware.

## Decision

This board, with this firmware, is accepted as an experimental bridge. It is the only exception to not using a microcontroller board.

- The flag `pico` turns it on. It is off by default until the bench accepts it.
- The firmware, its udev rule and its kernel module stay in their repository, and the user installs them from there. Interpres copies and distributes nothing of them.
- Without that module, only the serial ports are offered.

## Consequences

- The product still does not need, sell or make a board.
- Another firmware for the Pico, or another microcontroller, needs its own record.
- The safety rules are the same as for any other bridge. What the board needs from root, such as a second I2C bus, is turned on by the administrator and never by the daemon.
