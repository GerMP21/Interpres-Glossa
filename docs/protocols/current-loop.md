<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Sensors of 4 to 20 mA

Many industrial sensors of pressure, level or flow say their value with a current: 4 mA is one end of their range and 20 mA the other. The current goes through a resistor that you add, and Interpres measures the voltage over it.

## Before you connect it

**A mistake here can move a valve, stop a process or destroy the bridge and the computer.** Read [Safety with machinery](../safety.md) first.

1. **Opening a loop in service makes its PLC see 0 mA,** and it can act on that. Do it only with the written permission of the owner, and with the process stopped or the loop in manual. If the loop already has a test point with a resistor, use it, and open nothing.
2. **The input shares GND with your computer.** The resistor can only be the last thing before the negative of the supply of the loop. Anywhere else, up to 24 V reach the input and destroy it.
3. **Never connect the input to the terminals of a PLC.** For equipment in service, use an isolated module instead. The ones that speak Modbus already work with a [map](modbus.md).
4. Work with the laptop on its battery.
5. Connect the resistor first. **Measure the voltage over it with a multimeter.** It must be from 0 to 2.1 V with 100 Ω. Connect the input only then.

```text
 +24 V ----> sensor of 2 wires ----+---- resistor ---- 0 V of the supply
                                   |                    |
                                 input                 GND
                               (of the bridge or of the ADS1115)
```

## The resistor

| Resistor | 20 mA give | 21 mA give | For |
|---|---|---|---|
| 82 Ω | 1.64 V | 1.72 V | An MCP2221 with its reference of 2.048 V |
| **100 Ω** | 2.00 V | 2.10 V | An ADS1115. Also an MCP2221, which then sees nothing over 20.48 mA |
| 250 Ω | 5.00 V | 5.25 V | **Not for these inputs:** it can destroy one with a supply of 3.3 V |

Use one of 1 % or better, and declare its tolerance. Without it, the result says that its uncertainty is not known.

## Measure

With a channel of an MCP2221:

```console
$ interpres-cli loop read mcp2221-0001/adc 0 --resistor 100 --tolerance 1 --range "0..10 bar"
Input 0: Normal · 12.00 ± 0.15 mA · 5.00 ± 0.09 bar  (1.2000 V over 100 Ω ± 1 %)
The uncertainty has the tolerance of the resistor and one step of the input. The reference of the input was not compared with an instrument, so the real one is higher.
```

- **`--resistor` is always needed.** Interpres never assumes it.
- `--range` has the values of the sensor with 4 and 20 mA, from its label. They can be inverted, such as `"100..0 %"`. Without it, you see the current and the percentage.
- If the bridge does not report its reference, [measure it](adc.md#when-there-are-no-volts) and add `--reference`.

With input 0 of an ADS1115 at `0x48`, which sees smaller changes and needs a write for each measurement:

```bash
interpres-cli loop read mcp2221-0001/i2c 0x48:0 --resistor 100 --tolerance 1 --voltage 3.3
```

To repeat until Ctrl+C, add `--every 5`, with the seconds. A reading that fails appears as `no reading`, and nothing takes its place.

## What the state means

| Current | State | What to do |
|---|---|---|
| 4 to 20 mA | Normal | |
| 3.8 to 4, and 20 to 20.5 mA | At the limit | It is still a value, but what is measured is out of the range of the sensor |
| 3.6 to 3.8, and 20.5 to 21 mA | Unclear | Read it again and check the resistor. No value is shown |
| 3.6 mA or less, 21 mA or more | Possible fault signal | Look in the manual of the sensor for what it does when it fails |
| Less than 0.5 mA | Possibly open | Check the supply, the cable, and that the current goes through the resistor |
| The end of the scale | Over the scale | **Disconnect it.** The current is not known, and the input may be damaged |

Most sensors use those limits to signal a fault, from the recommendation NE 43 of NAMUR, but not all of them. We took the numbers from the manuals of manufacturers, because the document is sold. The limit of 0.5 mA is our own: an input always reads something. **None of these states says that the sensor is faulty.**

## Several sensors

Write them in a file, such as [this example](current-loop-example.toml):

```toml
[[sensor]]
name = "Tank pressure"
at_4_ma = 0
at_20_ma = 10
unit = "bar"
resistor_ohm = 100
tolerance_percent = 1
# Channel 0 of a bus such as mcp2221-0001/adc.
input = "0"
```

```bash
interpres-cli loop read mcp2221-0001/adc "Tank pressure" --sensors plant.toml
```

Without a name, it reads all the sensors of the file, which must be on that bus.

## If the resistor was wrong

The session keeps the voltages, so you do not have to measure again. While the session is open:

```bash
interpres-cli loop correct mcp2221-0001/adc 0 --resistor 98.6 --tolerance 0.5 --range "0..10 bar"
```

The [report](../sessions.md) calculates the readings of that input again, and shows both resistors. Nothing that was recorded changes.

## What it does not do

- It does not power the loop, generate a current, simulate a sensor or calibrate one.
- It does not read sensors of 0 to 20 mA or 0 to 10 V. With 0 to 20 mA, a broken cable looks like a value of 0.
- It does not speak HART.

**Its accuracy is `unmeasured`,** and it has only been tried with simulated inputs.
