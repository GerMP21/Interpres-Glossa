# Design

## Context

See `proposal.md` for the reasons. `Profile` describes the reads and calculates values without I/O, and `read_chip` in `interpres-common` does the reads through the daemon. It assumes an identifier of one byte, registers numbered with 8 bits, at most one fixed write, and values that are numbers.

What the datasheets say, read on 2026-12-26:

| | INA219 | ADS1115 | SHT31 | DS3231 |
|---|---|---|---|---|
| Document | TI SBOS448G | TI SBAS444E | Sensirion SHT3x-DIS | Maxim DS3231 |
| Addresses | 0x40 to 0x4f | 0x48 to 0x4b | 0x44, 0x45 | 0x68 |
| Identifier | none | none | none | none |
| When powered | Measures continuously | Asleep | Waits for a command | Keeps time |
| Needs a write | No | Yes, 3 bytes for each measurement | Yes, a command of 2 bytes | No |
| Values | Shunt 10 µV, supply 4 mV | 16 bits, by range | 16 bits, each with CRC-8 | BCD, and temperature of 0.25 °C |
| How it says that it is wrong | Overflow bit | Ends of the scale | CRC | Stopped oscillator (OSF) |

An INA219 can have any address of the ADS1115 and the SHT31, so an address alone never proves which chip it is.

## Goals / Non-Goals

**Goals:**

- Add chips without changing the daemon for each one.
- Never write when the chip can be read without it.

**Non-Goals:**

- Guessing the chip from its address.
- Continuous measurement and graphs.
- The programmable gain and calibration of the INA219: they would need writes, and the current can be calculated here.

## Decisions

### `Recognition` instead of `Identity`

An enumeration: `Identifier` as today, or `Content` with the reason and a function that checks the fixed bits. The BME280 does not change. Making the identifier optional was rejected, because a profile could forget the notice without anybody seeing it.

### Steps instead of a single write

A profile gives a list of steps: read a register, or send bytes, wait and read. Each writing step has its explanation, which the user sees. The function that gives the steps receives the settings, since the bytes of the ADS1115 depend on the input and the range.

A command to the SHT31 changes nothing that lasts, but on the bus it is a write, and Interpres cannot distinguish a harmless one from another. It goes through the same authorization, with no exception.

### SHT31 without stretching the clock

It uses the command `0x2400`, waits 20 ms (the longest measurement is 15.5) and reads 6 bytes. The one that stretches the clock, `0x2C06`, was rejected: the bridges have different limits for it, and a stuck bus is worse than a wait. An answer that is missing because the measurement did not end is an error, and is not asked again.

### INA219

It reads registers 1 and 2, in the state that it has when powered. If the configuration (register 0) is not the usual `0x399f`, somebody changed it: the values are still valid, since both scales are fixed, but the limits are others, so the result says it. The current is the shunt voltage divided by the resistor that the user declares. The registers of current and power are not used: they are 0 until somebody writes the calibration.

### ADS1115

One measurement for each request, with the input against GND or one of the four pairs, and the range. The usual range is ±4.096 V. Then it waits for the bit that says that it ended, at 128 samples per second. **No input can be over the supply of the chip plus 0.3 V, whatever the range is.** The screen and the page say it, because the range of 6.144 V invites to a mistake.

The comparator stays off, and the chip goes back to sleep by itself.

### DS3231

It reads registers 0x00 to 0x06, 0x0f, 0x11 and 0x12 in one read of 19 bytes, which the chip gives from a single moment. A date needs a value that is not a number, so `Quantity` has a text or a number. The century bit is shown as such and the year as 20YY, with that notice. The time has no zone: the difference is given with the local time and with UTC of this computer.

### Settings

A closed list for each profile: name, unit, limits and whether it is required. Commands use `--set shunt=0.1`, and scripts and the equivalent command keep them. An unknown name is an error.

### The chosen chip is recorded

Found while implementing it: a session has only bytes, and without an identifier a report cannot know that they are of an INA219, nor with which resistor. Guessing it from the address is a non-goal. So the clients say it: `DeclareChip` of `eco.interpres.I2c` receives the address, the name and the settings, and records them as the operation `i2c.chip`. It sends nothing to the bus, and the daemon does not know what the names mean. The report calculates the values again from the bytes that follow. A chip with an identifier is still recognized without it, as in old sessions.

## Risks / Trade-offs

- [The wrong profile on another chip gives values that look possible] → The notice is next to the values, and what can be checked is checked. The ADS1115 is the weakest: nothing in its registers is fixed, and its measurement writes. The confirmation says it.
- [Writing to another chip by mistake] → The user chooses the chip and sees the bytes. Addresses of memories (0x50 to 0x57) do not overlap with any of the four.
- [Modules with another shunt] → It is asked for, never assumed, although most have 0.1 Ω.
- [`interpres-decoders` changes its interface] → It is not published yet (`pc-906`).

## Migration Plan

Old sessions keep their bytes and are shown as before. The new operation is an addition to the published format.
