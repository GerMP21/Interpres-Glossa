# Design

## Context

See `proposal.md` for the reasons. The daemon already gives volts of the MCP2221 with their raw value and their scale (`AdcReading`), and `pc-511` gives those of an ADS1115 through its profile. What is missing is a calculation, and a way to record what the user knows about the loop.

The limits come from the recommendation NE 43 of NAMUR. The document is sold, and it was not read: 3.8, 20.5, 3.6 and 21 mA were taken on 2026-12-26 from pages of [Beckhoff](https://infosys.beckhoff.com/content/1033/el3182/4004665227.html), [Vaisala](https://docs.vaisala.com/r/M212411EN-B/en-US/GUID-E40476FD-D92F-4BE2-ABBD-CF64B0D2D65A) and [Analog Devices](https://ez.analog.com/ez-blogs/b/engineerzone-spotlight/posts/functional-safety-of-4-20ma-networks). They differ on whether 3.6 and 21 themselves are a fault. We count them as such, because hiding a fault is worse.

## Goals / Non-Goals

**Goals:**

- One calculation for every input, with its source always visible.
- That nobody burns an input or stops a process by following our page.

**Non-Goals:**

- The INA219 as a meter of the loop. With its usual 0.1 Ω, one step is 0.1 mA, which is too coarse.
- Isolated modules that speak Modbus. They already work with a Modbus map, and the guide says it.
- Fast signals and HART, which is a modulation over the same current.

## Decisions

### Pure calculation in `interpres-decoders`

`loop_current` receives volts, the step, whether it is saturated and the settings, and gives the current, the state, the value and the uncertainty. The commands, Glossa and the report use the same one. Scripts do not have loops: their `adc` and `chip` lines already record the voltages.

### What is recorded

The session has the operations of the input, as always, and before them the settings of the loop. The only annotation that existed is the free text of the user, so there is a new operation, `loop.declare`, made like `i2c.chip` of `pc-511`: a method of the interface of the input, `DeclareLoop`, which sends nothing and only records.

The report calculates again from the measured voltage, so a wrong resistor can be corrected without measuring again. The correction is another `loop.declare`, with `corrects`, and it never changes the first one. It is for the readings since the last declaration that did not correct, so that a second sensor on the same input does not change the first. A closed session cannot be corrected, because nothing is added to it: `loop correct` works while it is open.

### The resistor

100 Ω is the recommended one for both inputs: 21 mA give 2.1 V. That is over the internal reference of 2.048 V of the MCP2221, so with that one the fault zone over 20.48 mA is read as saturated; the page recommends 82 Ω for it. An ADS1115 with ±4.096 V reads both. The usual 250 Ω of a PLC gives 5.25 V and is only for inputs that accept it.

A step is 0.02 mA with an MCP2221 at 2.048 V and 100 Ω, and 0.00125 mA with an ADS1115 at ±4.096 V.

### States

The order of the checks is: input saturated or without reference, open loop, fault, unclear, at the limit, normal. Only the last two show the value of the sensor. Between 3.6 and 3.8 mA, and between 20.5 and 21, the current is not a valid value nor a declared fault, so it is called unclear.

"Open loop" is under 0.5 mA and not exactly 0, because an input always reads something. It is our own limit, and the page says it.

### Uncertainty

The tolerance of the resistor and one step of the input are added, which gives the worst case, and not a statistical one. The reference of the bridge is not measured (`pc-903`), so the result always says it.

### The guide first

A loop in service feeds a PLC that can open a valve. **Opening it to insert a resistor makes the PLC see 0 mA.** The page starts with that: with the written permission of the owner, with the process stopped or the loop in manual, and with the resistor already in place in a test point when there is one. It also says that the input shares GND with the computer, so it can only go at the end of the loop next to its negative, and that an isolated module is needed in any other case. It does not suggest measuring over the terminals of the PLC.

### File of sensors

TOML, as the Modbus maps: `name`, `at_4_ma`, `at_20_ma`, `unit`, `resistor_ohm`, `tolerance_percent` and `input`. Inverted ranges are valid, since some sensors give 20 mA when empty.

## Risks / Trade-offs

- [Ground loops and equipment at 24 V destroy the bridge] → The guide, the warning before measuring and the recommendation of an isolated module for equipment in service.
- [A sensor with another convention for faults] → The result says "may be signalling", and the page how to check it in its manual.
- [0 to 20 mA or 0 to 10 V sensors] → Not supported. With 0 to 20 mA, an open loop cannot be distinguished from a value of 0.

## Migration Plan

It only adds. Old sessions are read as before.
