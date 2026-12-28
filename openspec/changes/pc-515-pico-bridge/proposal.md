# Proposal

## Why

A Raspberry Pi Pico with the firmware [Pico USB I/O Board](https://github.com/GerMP21/pico-usb-io-board) gives I2C, SPI, four serial ports, GPIO and an ADC through one cheap board and drivers of the kernel. Germán wants to use one, and Interpres does not know it.

## What Changes

- **A decision that changes a rule.** The project said that it uses no custom microcontroller board. Germán accepted this one on 2026-12-28, as an exception with its own decision record.
- The board is recognized as one bridge, with its serial number, its limits and its 3.3 V.
- Its first and second I2C buses, up to four SPI chips, four serial ports, single readings of the ADC, and GPIO levels and outputs.
- Everything of it is behind the flag `pico`, off by default, and is announced as never tested on the bench.
- The pins that belong to another bus are not offered as GPIO.
- The serial port of its logic analyzer, and the GPIO chip that Linux makes from its PWM, are never offered as what they are not.
- Tests against the emulator of the firmware, with the real drivers, in the disposable VM.

GPIO edges, the logic analyzer, 1-Wire and PWM have their own changes (`pc-516` to `pc-519`). Recording the ADC without stopping is left out: it can only be set up by writing in `/sys`, which the service sees as read-only on purpose. The firmware and its kernel module stay in their own repository, and nothing is copied from them.

## Capabilities

### New Capabilities

- `pico-bridge`: offers the Pico board as one experimental bridge, and says what is missing, what is off and what each pin is for.

### Modified Capabilities

- `bridge-discovery`: a second I2C bus with a name that does not change.
- `adc-measurement`: only the channels that reach a pin of the circuit.

## Impact

- The table of bridges, the discovery, the udev rules, the flags and their documentation.
- `CLAUDE.md` and a new decision record, which extends [ADR 0005](../../../docs/adr/0005-usb-bridges-supported-in-the-mvp.md).
- Needs, installed by the user: the firmware 0.15, its udev rule and its module `pico-io`. None has been released yet.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-006, pc-009, pc-012, pc-013, pc-102, pc-301, pc-304, pc-514, pc-900
- PRD references: RF-02, RF-03, RF-10 to RF-12; PRU-23
