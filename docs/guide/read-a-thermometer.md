<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Read a DS18B20 thermometer

**You need:** a [Raspberry Pi Pico](../pico.md) with its firmware and its kernel module, the thermometer, and a resistor of 4.7 kΩ.

## Connect

With everything off:

| Thermometer | Pico |
|---|---|
| GND, often black | GND |
| Supply, often red | 3V3 (OUT), **never VBUS**, which is 5 V |
| Data, often yellow or white | GP11 |

Then join the **resistor of 4.7 kΩ** between data and 3V3. Without it nobody answers. Some modules have it.

The colors change with the manufacturer: check them. A thermometer that is connected backwards gets hot and can burn you.

Several thermometers can share the three wires, with only one resistor. Connect them one at a time and look for devices each time, so you know which number is which.

## Turn on the bus

GP11 is GPIO until the administrator [turns on 1-Wire](../protocols/one-wire.md#turn-it-on).

## With Glossa

1. Open **1-Wire** of the board, and press **Look for devices**.
2. Choose 3.3 V, and confirm.
3. Press **Measure** next to the thermometer.

![The 1-Wire page of Glossa, with one thermometer](../images/sessions-pico-onewire-1200.png)

If a later measurement fails, the last value stays with its time, and the failure appears below it.

## With the terminal

```console
$ interpres-cli onewire search pico-e660/onewire --voltage 3.3
$ interpres-cli onewire read pico-e660/onewire 28-0403020164ff --voltage 3.3
```

## If it does not work

- **No response observed:** look at the resistor, the supply, GP11 and a short. All of them look the same.
- **85 °C:** it may not have measured. Look at its supply wire, and measure again.
- **Damaged answers:** make the cable shorter.

Compare it with another thermometer before you sign a value. **Nobody has read a real one with Interpres yet**.
