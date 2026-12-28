<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# ADC

Of the [bridges](../bridges.md) that Interpres knows, two have analog inputs. The MCP2221 has up to three, on GP1, GP2 and GP3, with 10 bits. The examples of this page are with one. The [Raspberry Pi Pico](../pico.md), which is experimental, has [three with 12 bits](#a-raspberry-pi-pico).

**Never apply more than the supply voltage of the chip to a pin, nor less than 0 V.** To measure a higher voltage, use a resistor divider.

## Read

```console
$ interpres-cli adc read mcp2221-0001/adc 0
1.462 V (raw 731 of 1023, reference 2.048 V, internal and nominal)
Channel 0 is number 1 of the pins configured as analog, in order from GP1.
```

The voltage is the raw value multiplied by the reference and divided by the steps of the converter, which are 1024 with 10 bits. **Its accuracy is `unmeasured`:** the reference is nominal, and Interpres has not been compared with an instrument.

## When there are no volts

```console
$ interpres-cli adc read mcp2221-0001/adc 1
Raw 731 of 1023, reference unknown
Channel 1 is number 2 of the pins configured as analog, in order from GP1.
Volts were not calculated: the driver reports the same scale for the 1.024 V reference and for the USB supply. Measure the supply and declare it with `--reference`.
```

The kernel driver reports the same scale for two references that differ by about five times. Interpres does not guess. Measure the supply of the chip with a multimeter and declare it:

```console
$ interpres-cli adc read mcp2221-0001/adc 1 --reference 5.04
3.598 V (raw 731 of 1023, reference 5.04 V, declared by the user)
Channel 1 is number 2 of the pins configured as analog, in order from GP1.
```

Only a reference that the bridge can have is accepted: from 1 V to 5.5 V in an MCP2221, and only 3.3 V in a Pico.

## A Raspberry Pi Pico

Its channels 0, 1 and 2 are always GP26, GP27 and GP28, from 0 to 3.3 V. Its reference is its own supply, so the volts are as exact as those 3.3 V. Its channel 3 measures the board itself, and is not offered.

## When the value is impossible

Interpres knows which values the converter of each bridge can give. With another one, for example 3000 from a converter of 10 bits, the reading fails instead of giving a wrong voltage. Report it with the model of the bridge.

## Channels and pins

In an MCP2221, the kernel only creates channels for the pins that are configured as analog in the chip, and numbers them in order. **If only GP3 is analog, it is channel 0.** If no pin is, the bridge has no `adc` bus.

Interpres never changes the function of a pin. The configuration is stored in the chip, and Microchip's MCP2221 utility changes it.

The kernel module has an option, `gpio_mode_enforce`, that turns **every** pin into GPIO and disables the ADC. It is off by default. To use it, create `/etc/modprobe.d/interpres-mcp2221.conf` with `options hid_mcp2221 gpio_mode_enforce=1` and connect the bridge again.

The reference is also read from the chip's stored configuration when it is connected.
