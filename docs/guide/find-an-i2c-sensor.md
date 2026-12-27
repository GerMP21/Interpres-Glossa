<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Find an I2C sensor

**You need:** an adapter with I2C, such as an MCP2221, and the voltage of the sensor.

## Connect

1. **Measure.** The adapter and the sensor must use the same voltage. 5 V can destroy a sensor of 3.3 V.
2. With everything off, join GND to GND, SDA to SDA and SCL to SCL.
3. SDA and SCL need a resistor to the supply, of about 4.7 kΩ. Most modules have it.

## With Glossa

1. Open **I2C** of your adapter, and press **Scan the bus**.
2. The addresses that answer have a `●`. Press one.
3. If the chip is in **Known chips**, press **Read values**.

![The I2C map of Glossa, with two devices that answered](../images/sessions-i2c-1200.png)

## With the terminal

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

There is something at `76`. If it is a BME280, this gives its values:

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

If the chip was asleep, measuring needs one write, so it asks for the voltage and your password.

It also knows these. **None of them can say which chip it is,** so look at the marking of the module:

| Module | Usual address | Command |
|---|---|---|
| INA219, current and voltage | `40` | `interpres-cli i2c profile BUS 0x40 ina219 --set shunt=0.1` |
| ADS1115, four analog inputs | `48` | `interpres-cli i2c profile BUS 0x48 ads1115 --set input=0 --voltage 3.3` |
| SHT31, temperature and humidity | `44` | `interpres-cli i2c profile BUS 0x44 sht31 --voltage 3.3` |
| DS3231, clock | `68` | `interpres-cli i2c profile BUS 0x68 ds3231` |

What each value means, and what to be careful with: [Values with units](../protocols/i2c.md#values-with-units).

## If nothing answers

That does not prove that the sensor is broken. In this order:

1. Does it have supply? Measure it at its own pins.
2. Are SDA and SCL the right way round?
3. Do both lines have about the voltage of the supply when nobody speaks? If not, the resistors are missing.
4. Does it take 400 kHz? An MCP2221 has only that speed.
5. Try with a shorter cable.

**Do not scan a circuit that you do not know if it controls something.** A scan sends a short message to every address, and some chips change. More in [I2C](../protocols/i2c.md).
