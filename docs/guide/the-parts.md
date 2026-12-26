<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# The parts

```text
 Glossa ----------+
 (windows)        |
                  |  D-Bus     +-----------+     +---------+     +---------+
 interpres-cli ---+----------> | Interpres | --> | drivers | --> | USB     | --> circuit
 (terminal, SSH)  |            | (service) |     | of the  |     | adapter |
                  |            +-----------+     | kernel  |     +---------+
 your program ----+              |       |       +---------+
                                 |       |
                                 |       +--> BlueZ, NetworkManager (radios)
                                 v
                              sessions on the disk

 another computer ... encrypted, only to look, off by default ...> Interpres
```

## One owner of the hardware

Only Interpres opens the adapters. Glossa, the terminal and any other program ask it. That has consequences that you will notice:

- **The safety rules cannot be avoided** by using another program, because they are in the service.
- **Two programs cannot mix** on the same bus. The second one receives `busy`, and the name of the first.
- **Closing the window does not leave a relay on.** The service turns the lines into inputs when a program disappears.
- **It works over SSH**, with the same permissions and the same records.

## Who does what

| Part | What it does | What it cannot do |
|---|---|---|
| Interpres | Opens the adapters, checks, records, and gives the data to whoever asked | It is never the administrator. Its only privilege is to configure CAN adapters |
| Glossa | Shows and asks | Opens no hardware |
| `interpres-cli` | The same, in text. It also reads recordings by itself | Opens no hardware |
| polkit | The service of the system that asks for your password | |
| BlueZ and NetworkManager | The Bluetooth and WiFi of the system | |
| `interpres-ble-capture` | Records Bluetooth traffic, only if you turn it on | Has no network and no access to files |
| `sigrok-cli` | Talks to the logic analyzer. It is of another project, and you install it apart | |

## How the data travels

- **Orders and answers** go by D-Bus, the message system of Linux.
- **Fast data**, such as a CAN bus, goes by a direct channel. If a window is slow, it loses only its own copy: the record is complete.
- **Each bus has its own thread**, and each operation has a time limit. If an adapter hangs, only that bus is marked as `degraded`.
- **The decoders are the same** for live traffic and for a recording, so both give the same result.

## Why it uses the drivers of Linux

The kernel already knows how to talk to these adapters, and is maintained by many people. There are two exceptions, which other programs use directly: the logic analyzer, for which it has no driver, and the radio receiver, whose driver is only for television.

Whoever wants to write a program can start with the [API](../api.md).
