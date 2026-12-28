<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# I2C

## Wiring

1. **Check the voltage first.** Both sides must use the same one. The MCP2221 and the CP2112 work at 3.3 V unless their board says otherwise.
2. Connect GND to GND, SDA to SDA and SCL to SCL.
3. SDA and SCL need pull-up resistors to the supply, usually 4.7 kΩ. Many modules already have them.
4. Power the device before scanning.

The clock depends on the bridge, and Interpres never changes it: [400 kHz in an MCP2221 and 100 kHz in the others](../bridges.md#i2c-limits), except the [Pico](../pico.md), whose administrator chooses it. In a bridge whose administrator can choose it, the one that counts is the one that the kernel says at that moment. A program that asks for another one gets an error, and nothing is sent.

## Scan

```console
$ interpres-cli i2c scan mcp2221-0001/i2c
     0  1  2  3  4  5  6  7  8  9  a  b  c  d  e  f
00:                         -- -- -- -- -- -- -- --
10: -- -- -- -- -- -- -- -- -- -- -- -- -- -- -- --
20: -- -- -- -- -- -- -- -- -- -- -- -- -- -- -- --
30: -- -- -- -- -- -- -- -- -- -- -- -- -- -- -- --
40: -- -- -- -- -- -- -- -- -- -- -- -- -- -- -- --
50: -- -- -- -- -- -- -- -- -- -- -- -- -- -- -- --
60: -- -- -- -- -- -- -- -- -- -- -- -- -- -- -- --
70: -- -- -- -- -- -- 76 --
24 addresses were probed by reading a byte, and the rest with a quick write.
Scanning sends traffic to every address, and can change the state of some devices.
```

| Mark | Meaning |
|---|---|
| `76` | A device answered at that address |
| `--` | No response observed |
| `UU` | A kernel driver uses it, so it was not probed |
| `!!` | The probe failed. The reason is shown below the table. |
| `??` | Not tested, because the bus failed or took too long |

**Scanning is not harmless.** It sends the address (quick write) or reads one byte. Interpres reads at 0x30-0x37 and 0x50-0x5F, where some memories could take a quick write as a real one. A CP2112 and a Pico have no quick write, so they read everywhere, and reading clears the state of some chips. Do not scan a circuit that you do not know if it controls something.

An answer only proves that something is there. Many different chips share an address.

If nothing answers on a CP2112, there may be no devices or the bus may be stuck: its driver reports both the same way.

A [Pico](../pico.md) tells them apart: silence, a device that refused a byte, something that holds the bus, and another master that won it are four different errors. Interpres repeats none of them.

## Read

```console
$ interpres-cli i2c read mcp2221-0001/i2c 0x76 --register 0xd0
60
```

```console
$ interpres-cli i2c read mcp2221-0001/i2c 0x76 --register 0x88 --length 18
70 6b 43 67 18 fc 7d 8e 43 d6 d0 0b 27 0b 8c 00
f9 ff
```

- `--register` selects where to read. Its number is sent to the device, but Interpres counts the whole operation as a read.
- `--wide` sends the register as 16 bits with the high byte first, as large EEPROMs expect. **Use it only if the datasheet says so:** a chip with 8-bit registers would take the second byte as a value to store.
- Without `--register`, it reads from wherever the device is.
- A read that is longer than the [bridge allows](../bridges.md#i2c-limits) is rejected. It is never split.
- **Some chips change when they are read.** Interpres never repeats a read by itself.

## Values with units

```console
$ interpres-cli i2c profile mcp2221-0001/i2c 0x76 bme280 --voltage 3.3
BME280 at 0x76
  Temperature     25.08 °C   from 0xfa-0xfc, calibration 0x88-0x8d
  Pressure      1006.53 hPa  from 0xf7-0xf9, calibration 0x8e-0x9f, temperature
  Humidity        44.82 %RH  from 0xfd-0xfe, calibration 0xa1 and 0xe1-0xe7, temperature
Bytes
  0x88  70 6b 43 67 18 fc 7d 8e 43 d6 d0 0b 27 0b 8c 00
  0x98  f9 ff 8c 3c f8 c6 70 17 00 4b
  0xe1  72 01 00 13 29 03 1e
  0xf7  65 5a c0 7e ed 00 6d 60
```

- The identifier is checked first. A BMP280 at the same address is reported, and nothing else is read.
- **If the chip is asleep, starting a measurement is a write:** it is explained, needs `--voltage` and asks for a [confirmation](../security.md). After it, the chip sleeps again.
- If any register cannot be read, no value is shown.
- The values are calculated as the datasheet says. Their accuracy is `unmeasured`.

[Chip profiles](../chip-profiles.md) lists the known chips and explains how to add one.

### A current with an INA219

```console
$ interpres-cli i2c profile mcp2221-0001/i2c 0x40 ina219 --set shunt=0.1
INA219 at 0x40
  Shunt voltage     10.00 mV   from 0x01, scale 0x00
  Supply voltage    6.000 V    from 0x02
  Current          100.00 mA   from 0x01, shunt resistor
It could not be confirmed that this is the chip, because it has no identifier. Every address of an INA219, from 0x40 to 0x4f, is also used by other chips.
Chosen by the user: Shunt resistor 0.1 Ω.
Bytes
  0x00  39 9f
  0x01  03 e8
  0x02  2e e2
```

- **`shunt` is the resistor that the current goes through,** in ohms. Read it on the module: `R100` is 0.1 Ω. Without it, both voltages are shown and the current is not.
- An INA219 has no identifier. The notice appears every time, because another chip at that address could give numbers that look possible. Bits that an INA219 cannot have are rejected.
- It is only read, so it needs no password.

### A voltage with an ADS1115

```console
$ interpres-cli i2c profile mcp2221-0001/i2c 0x48 ads1115 --set input=0 --voltage 3.3
ADS1115 at 0x48
  Voltage        1.5000 V    from 0x00, scale 0x01
It could not be confirmed that this is the chip, because it has no identifier. Nothing in the registers of an ADS1115 is fixed, and other chips use its addresses, from 0x48 to 0x4b.
Chosen by the user: Input 0, Range 4.096 V.
Bytes
  0x01  c3 83
  0x00  2e e0
```

- `input` is `0` to `3` against GND, or a difference: `0-1`, `0-3`, `1-3` or `2-3`.
- `range` is `6.144`, `4.096`, `2.048`, `1.024`, `0.512` or `0.256` V. A smaller one sees smaller changes.
- **No input can be over the supply of the chip plus 0.3 V, whatever the range is.** With a supply of 3.3 V, the range of 6.144 V does not make 5 V safe.
- Each measurement is a write of 3 bytes, so the first one asks for your password. Check the address first: another chip would store them.

### An SHT31 and a DS3231

- The **SHT31** measures when it receives a command, which is a write. Each value comes with its CRC, and if one is wrong no value is shown.
- The **DS3231** is only read. Its date appears with how far it is from this computer, in local time and in UTC, because the clock does not say which one it keeps. If it says that it stopped, for example without its battery, the date is marked as not reliable. Interpres does not set it.

## Write

```console
$ interpres-cli i2c write mcp2221-0001/i2c 0x76 --register 0xf4 0x27 --voltage 3.3 --verify
Wrote 1 byte to 0x76, register 0xf4. The device returned the same when read.
```

- `--voltage` declares the voltage of the circuit. Writes are rejected without it.
- The system asks for a [confirmation](../security.md) before anything is sent.
- `--verify` reads the register afterwards and compares it. It is optional because some registers change when they are read, or cannot be read.
- `--memory` is required at 0x50-0x57, where most EEPROMs are. **Writing there can erase calibration or configuration data for good, so read and keep the content first.** The address does not prove that it is a memory.
- Every attempt is recorded in the session, in [`escrituras.log`](../sessions.md#the-files-of-a-session).

**Interpres never repeats a write.** If the result is unknown, read the register before trying again.

A program can also write and then read without releasing the bus, with [`Transfer`](../api.md#i2c). No bridge accepts longer combinations.
