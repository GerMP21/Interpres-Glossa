<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# GPIO

Lines are numbered from 0. In the MCP2221, line 0 is GP0. In the CP2112, line 0 is GPIO.0. In a [Raspberry Pi Pico](../pico.md#pins), line 0 is GP0, which belongs to a serial port.

## Look

```console
$ interpres-cli gpio list mcp2221-0001/gpio
Line  Direction  Used by  Name
0     input      -        GP0
1     input      -        GP1
2     input      -        GP2
3     input      -        GP3
```

```console
$ interpres-cli gpio get mcp2221-0001/gpio 0
Line 0 is low.
```

A line that the bridge needs for something else has its reason in **Used by**, and Interpres does not read or change it. Only the Pico has some: the pins of its I2C, SPI and serial ports, and two of the board.

Reading never changes the direction of a line. A pin of the MCP2221 that has another function, such as the [ADC](adc.md), gives an error and is left as it is.

## Control a relay

1. **Do not connect a relay coil to the pin.** A pin only gives a few milliamperes. Use a module with a transistor or an optocoupler, whose input accepts the voltage of the bridge.
2. **Add a resistor that decides the safe state,** for example 10 kΩ from the input of the module to GND if it turns on with a high level. Without it, the relay can turn on by itself whenever the line is an input.
3. Connect GND to GND.
4. Turn it on:

```console
$ interpres-cli gpio set mcp2221-0001/gpio 0 high --voltage 3.3 --hold 0.1
Line 0 is high. It becomes an input when this command ends.
Line 0 is an input again.
```

- Without `--hold`, the line stays until Ctrl+C.
- The system asks for a [confirmation](../security.md) first.
- Interpres reads the line after setting it. If it has the other value, something is forcing it, and you get an error.

**The line becomes an input when the command ends, even if it is killed or the terminal closes.** The exceptions are:

- **If the Interpres daemon itself is killed, the line stays as it was.** The same happens if the computer hangs.
- If the bridge is disconnected, the state is unknown, and the session records it.

So do not use this for anything that is dangerous if it stays on.

When a line becomes an output, it can have its previous value for an instant before the new one: that is how both bridges work.

## Watch a button

```bash
interpres-cli gpio watch mcp2221-0001/gpio 1 --every 50
```

This reads the line every 50 ms and shows each change that it sees. **Shorter changes are lost.**

No bridge announces edges for now. The MCP2221 has no interrupts, and the driver of the CP2112 reads the lines every few milliseconds, so Interpres does not present that as edges. To measure pulses, use a logic analyzer.
