<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# With nothing connected

Without any adapter, Interpres uses what the computer already has, and works with what was recorded before.

## With the radios and the network

| What | Command | It needs |
|---|---|---|
| See which WiFi networks reach this place | `interpres-cli wifi scan` | WiFi, and NetworkManager |
| Follow a signal while you move an antenna | `interpres-cli wifi watch` | The same |
| Find Bluetooth LE sensors | `interpres-cli ble scan` | Bluetooth, and BlueZ |
| See what one offers, and read it | `interpres-cli ble inspect ADDRESS` | The same |
| Receive what a board sends by UDP | `interpres-cli net udp listen 5005` | A network |
| Wait for a device that connects by TCP | `interpres-cli net tcp listen 5006` | A network |
| Connect to a device and see what it says | `interpres-cli net tcp connect 192.168.1.40:80` | A network |
| Read a PLC or a meter with Modbus TCP | `interpres-cli modbus tcp read 192.168.1.50 holding 100 2` | A network, and [turning on `modbus_read`](read-modbus.md) |

- If a radio is missing or off, the command says why and what to do. Interpres never turns one on.
- Sending a message, or reading with Modbus, asks for your password. Listening does not, if you are at the computer.
- In Glossa they are in **Radios and network**, on the first page.

![Bluetooth LE in Glossa](../images/sessions-ble-1200.png)

## With files

None of these needs the service to be running:

| What | Command |
|---|---|
| Decode a capture of a logic analyzer | `interpres-cli logic decode FILE i2c` |
| Read a recording of a machine | `interpres-cli j1939 monitor --file can0.log` |
| See who was on an ISOBUS | `interpres-cli isobus nodes --file can0.log` |
| Read a recording of Modbus | `interpres-cli modbus sniff --file transacciones.jsonl` |
| Write a report from an exported session | `interpres-cli session report FILE` |
| Check that an exported session did not change | `interpres-cli session verify FILE` |
| Check a script | `interpres-cli script check FILE` |

You can record in the field and study it later in another computer. The [samples of the repository](first-ten-minutes.md#3-read-a-signal-that-somebody-recorded) let you try it now.

## With another computer

You can look at the equipment that is connected to somebody else's computer. The person who shares has to turn it on first, since it is off in a new installation, with `net_api = true`. Whoever looks turns nothing on. See [Guide somebody remotely](guide-somebody-remotely.md).

## What is off

`ble_capture = true` permits recording the [traffic of a Bluetooth device](../protocols/ble.md#record-the-traffic-of-a-device), to find out why it disconnects. It is off because that file can have personal data. The rest of this page works in a new installation, except sharing.
