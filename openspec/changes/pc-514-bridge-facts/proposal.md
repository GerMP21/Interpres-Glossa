# Proposal

## Why

Interpres applies some facts of its first bridges to every bridge. With another one, such as a board with an ADC of 12 bits, it would show a voltage four times too high without any notice, accept a voltage that destroys the bridge, or claim that a serial port had no errors when nobody counted them.

## What Changes

- **The ADC stops being only for the MCP2221.** The resolution, the channels, the accepted references, the meaning of the kernel's scale and the notes belong to each bridge. Offsets and negative values are understood.
- A value that the converter cannot give is an error, never volts.
- **BREAKING** for bridges with fixed levels: a declared voltage that the bridge does not support is rejected.
- Serial errors are only reported as counted if that is known for the bridge. Otherwise they are "unavailable", and the speed detection does not take a zero as evidence. **This corrects today's results:** the drivers of the CP210x, the CH340 and MaxLinear answer with zeros and never count.
- The clock of I2C can be fixed or go from a lowest to a highest value. With the second kind, the one that the kernel uses at that moment is what counts.
- A bus can need a certain driver, and is not offered with another one.
- Each bridge says why it does not announce GPIO edges.
- Lines that a bridge needs for itself or for another of its buses are not offered as GPIO.
- A bridge can require a minimum firmware version.

It does not add any bridge. The Pico USB I/O Board, which showed these problems, needs a decision of Germán first: `CLAUDE.md` says that the tool uses no microcontroller board, and ADR 0005 lists the bridges. It does not deliver edges nor change the clock of I2C either: the first bridge that can do it will need its own change. It does not let users edit these facts, nor add speeds or formats to the detection.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `adc-measurement`: any resolution, sign, offset and reference, by bridge.
- `glossa-gpio-adc`: the channels and notes of the bridge, instead of the ones of the MCP2221.
- `bridge-discovery`: more declared limits, and the firmware version.
- `device-access-policy`: voltages, lines, drivers and firmware that are refused.
- `i2c-read`: a clock that is not fixed.
- `serial-terminal`: counters that are not known to work.
- `serial-speed-detection`: a zero that is not evidence.

## Impact

- The table of bridges of the daemon, and its ADC, GPIO, I2C, serial and voltage services.
- **BREAKING** `AdcReading` changes its fields in the D-Bus API. Nothing has been released, so the major version stays the same.
- The published format of the sessions gets one more field. Old sessions are read as before.
- `docs/bridges.md`, the pages of each protocol, the guide and the wiki.
- It is outside the MVP: nothing before waits for it.
- Depends on: pc-007, pc-012, pc-013, pc-103, pc-205
- PRD references: RF-02, RF-03; it extends the honesty of the results
