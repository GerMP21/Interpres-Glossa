<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# See the faults of a machine

> **Read [Safety with machinery](../safety.md) first**, and connect as in [Listen to CAN](listen-to-can.md).

It works with machines that speak J1939, such as many tractors, harvesters, trucks and engines. It is not for cars: OBD-II needs to send requests.

## With Glossa

Open **CAN, J1939, ISOBUS**, press **Listen**, and then **Faults**.

![The faults of a simulated machine in Glossa](../images/sessions-can-faults-1200.png)

## With the terminal

```bash
interpres-cli j1939 monitor candlelight-0001/can0 --changes --pgn 65226
```

You can try it now with a sample recording, from the root of the repository:

```console
$ interpres-cli j1939 monitor --file tests/data/machine.log --changes --pgn 65226
    0.400000  00     65226   no active faults
    6.400000  00     65226   1 active fault, amber warning lamp on
    6.400000  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), once
    8.500000  00     65226   2 active faults, red stop lamp on, amber warning lamp on
    8.500000  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), 2 times
    8.500000  00     65226     SPN 100 FMI 1: Engine oil pressure, below normal (most severe), once
```

## What it says

- **SPN** is what is being measured, and **FMI** is what is wrong with it. Look for both numbers in the workshop manual.
- **A fault is what a module noticed**, not which part is broken. Suspect the cable, the connector and the supply before the sensor.
- **No active faults** does not prove that all is well. It says for how long it listened and how much was lost.
- **unknown** is a message of the manufacturer, whose meaning is not public. You can [add the ones of your manual](../protocols/j1939.md#add-parameters).
- It cannot clear a fault, since that needs to send.

For an implement that does not talk to its tractor, see [who is on the ISOBUS](../protocols/j1939.md#who-is-on-the-isobus).
