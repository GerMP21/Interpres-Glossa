<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Jobs with Modbus

**Listen first, and read only if it is not enough.** Listening sends nothing. Reading sends requests, and a second master can stop a pump. [The conditions to read](../safety.md#listening-to-modbus-is-not-reading-from-modbus) apply to every example here, as does the owner's authorization.

Modbus is off in a new installation: set `modbus_read = true` and [restart the service](../protocols/modbus.md#listen).

**Tested, for all of them:** listening, reading and maps of registers, with simulated devices on pseudoterminals. **No example has been tried on its equipment.**

## EJ-03 A plant with an old PLC

*Show the client what is failing.*

```bash
interpres-cli uart detect ftdi-A50285BI/uart0
interpres-cli modbus sniff ftdi-A50285BI/uart0 --baud 9600 --seconds 300
```

The devices with "no response observed" and the ones that refuse a request are the first suspects. The [report](../sessions.md#report-for-a-client) shows them with their times.

- **Confirm on the equipment:** that the port is RS-485 and speaks Modbus RTU, the speed, the format, and which wire is A.

## EJ-06 A milk cooling tank

*The temperature of the tank and the registers of its controller.*

If the controller already talks to a display, listen: the temperature is in that traffic. If nothing asks it, and the milk does not depend on this network, read with the table of its manual:

```bash
interpres-cli modbus read ftdi-A50285BI/uart0 holding 100 2 --baud 19200 --device 1
```

- **Confirm on the equipment:** that it has Modbus, its address, and the register and scale of the temperature. Compare with a thermometer before you trust a value.

## EJ-07 A pivot that stops at night

*What happened before it stopped.*

Leave the laptop listening all night, with its charger only if the adapter is isolated:

```bash
interpres-cli session open "Pivot, night of the 25th"
interpres-cli modbus sniff ftdi-A50285BI/uart0 --baud 9600 --seconds 43200
```

Then look in the session for the last answers before the stop. If the controller does not speak Modbus but sends text, use `uart monitor`.

- **Confirm on the equipment:** the protocol, and that there is enough disk: [the losses](../sessions.md#what-is-guaranteed) say if anything is missing.

## EJ-08 The pumps of a building

*Which one stopped, before calling the service.*

It is like EJ-03, with the controllers of the pumps. **Do not connect anything to a lift.** Its safety circuit belongs to whoever maintains it, and even listening needs their agreement.

- **Confirm on the equipment:** the protocol, and with the maintenance company, what may be touched.

## EJ-09 The sensors of an air conditioning system

*What each sensor says, and which one lies.*

Put a thermometer next to each sensor, and compare it with the value in the traffic. A [map of registers](../protocols/modbus.md#with-names-and-units) gives names and units.

- **Confirm on the equipment:** that it is Modbus. Many systems use BACnet on the same kind of cable, which Interpres does not understand: it would only show invalid bytes.
