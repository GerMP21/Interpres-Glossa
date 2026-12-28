<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# 1-Wire

Interpres finds the devices of a 1-Wire bus and reads the temperature of **DS18B20** thermometers. It needs a [Raspberry Pi Pico](../pico.md) with its firmware and its kernel module. [How to connect a thermometer](../guide/read-a-thermometer.md) has the wires.

> **No real thermometer has been read yet.** It was tested with simulated ones, and with the real driver in a virtual machine.

## Turn it on

The bus is GP11, which is GPIO until the administrator changes it. `onewire show` says how it is, and sends nothing:

```console
$ interpres-cli onewire show pico-e660/onewire
The 1-Wire bus is off, and its pin is GPIO. To turn it on, until the board is disconnected:
  echo 1 | sudo tee /sys/bus/usb/devices/1-2:1.0/dln2-gpio.1.auto/onewire
```

To turn it on each time, add this line to the [rules of the board](../pico.md#what-is-off):

```
ACTION=="bind", SUBSYSTEM=="platform", DRIVER=="pico-gpio", ATTR{onewire}="1"
```

The kernel also needs its option `CONFIG_W1_CON`, which CachyOS and Arch have. Without it, `onewire show` says so.

## Look for devices

**In 1-Wire even reading sends commands.** So a search and a measurement need the voltage of the circuit and a [confirmation](../security.md), and are recorded before they are sent.

```console
$ interpres-cli onewire search pico-e660/onewire --voltage 3.3
28-060504030201  DS18B20
28-0403020164ff  DS18B20
```

The number is the one of the device, which nobody else has, and its first two digits are its family. The other families appear with their number, and cannot be read.

It takes about a second for each device, which is not measured yet. If a device leaves in the middle, there is an error and no list.

If nobody answers, the result is "no response observed". **A shorted line looks the same**, and so does a missing resistor.

## Measure

```console
$ interpres-cli onewire read pico-e660/onewire 28-0403020164ff --voltage 3.3
-10.1250 °C (12 bits)
```

It takes almost a second, and Interpres sends each command once. If something fails, it does not try again.

The decimals are the step of the thermometer, not its accuracy. Its datasheet says ±0.5 °C from -10 °C to 85 °C, and copies of the chip can be worse.

## When there is no temperature

| What arrived | What Interpres says |
|---|---|
| Nobody answered the reset | No response observed |
| Only ones | No response observed: the device left, or has another number |
| Only zeros | The line may be shorted. This answer has a right CRC, so it needs its own check |
| Another CRC, or bytes that a DS18B20 does not have | The answer is damaged |
| Outside -55 °C to 125 °C | It is not a temperature of a DS18B20 |

**Exactly 85 °C is doubtful.** A thermometer also has that value when it did not measure, for example because its supply failed. The value appears with that notice, in the report too, and measuring again usually settles it.

## In a script

```text
bus onewire
voltage 3.3
measure 28-0403020164ff
expect -15..-5
```

`expect` takes both ends of the range, in degrees. A doubtful 85 °C is never the expected value.

## Limits

- Each device needs its supply wire. Interpres does not give power through the line, which some call parasite power.
- One thermometer is measured at a time.
- There are no alarms, no change of resolution and no free bytes.
- **Do not search the same bus with other programs that use netlink.** Linux 7.3.9 has a defect: after such a search, disconnecting the board stops all the USB of the computer until it restarts. Interpres searches in another way.
