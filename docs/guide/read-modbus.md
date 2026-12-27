<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Read Modbus

> **Read [Safety with machinery](../safety.md) first.** Use an RS-485 adapter with isolation. Reading sends requests, and on a network that already has a master that **can stop a pump or an inverter**.

**Always listen first.** Many times it is enough.

## Turn it on

It is off in a new installation. Put `modbus_read = true` in `/etc/interpres/flags.toml`, and restart the service.

## Listen

Nothing is sent. In Glossa, open **Modbus RTU** and press **Listen**. In the terminal:

```bash
interpres-cli modbus sniff ftdi-A50285BI/uart0 --baud 9600
```

![Modbus traffic in Glossa](../images/sessions-modbus-heard-1200.png)

You see who asks, which registers, and what each device answers. If you only see invalid bytes, try another speed, `--format 8E1`, or exchange A and B.

## Read

Only if nobody else asks on that network: the usual master is stopped, and the person in charge knows it.

```bash
interpres-cli modbus read ftdi-A50285BI/uart0 holding 100 2 --baud 9600 --device 5 --voltage rs485
```

1. It listens for 10 seconds. If it hears anything, it stops there.
2. It asks for your password.
3. It asks the device, once.

It reads coils, inputs and registers. **It cannot write any of them.**

## Read a device of the network

If the device has Ethernet or WiFi, no adapter is needed. Nothing can be listened to first, so ask the person in charge who else reads it and whether it accepts one more connection.

In Glossa, open **Modbus TCP**, in **Radios and network**. In the terminal:

```bash
interpres-cli modbus tcp read 192.168.1.50 holding 100 2
interpres-cli modbus tcp read 192.168.1.50 holding 100 2 --every 5
```

It asks for your password for each device. [What to know before](../protocols/modbus.md#read-over-the-network).

## The numbers do not match the manual

| The manual says | Write |
|---|---|
| 40101 | `holding 100` |
| 30001 | `input 0` |
| Register 101, counting from 1 | `100` |

The values are from 0 to 65535, without scale or sign. A [map](../protocols/modbus.md#with-names-and-units) with the names and units of your device solves that.
