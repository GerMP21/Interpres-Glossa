<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# The safety rules

They are in the service, so they apply to Glossa, the terminal and any other program. No setting turns them off.

| Rule | What it means for you |
|---|---|
| **CAN only listens** | The adapter does not even acknowledge the frames that it receives. If it does not confirm that mode, it is not used |
| **Modbus never writes** | It can read with your password. On a serial line, it listens for 10 seconds first. Over the network it cannot listen, so it asks for each device |
| **Internal buses are not touched** | Only the USB adapters of [the table](../bridges.md) are used |
| **A write needs a voltage, a permission and a record** | [The path of a write](the-path-of-a-write.md) |
| **Nothing is written twice by itself** | After a timeout the result is `unknown` |
| **It is not the administrator** | Interpres refuses to start as root |
| **The network is closed** | Nothing listens until you ask. Remote access is off, and only to look |
| **Flash memories are only read** | It has no order to erase or program |
| **Simulated devices are not in the program** | A version for users cannot be compiled with them, so what you see comes from the equipment |

## Three that depend on you

The program cannot check these:

1. **The voltage**, before you connect.
2. **The isolation** of an adapter for machinery.
3. **The authorization** of the owner, in writing.

Read [Safety with machinery](../safety.md) before you connect to anything that moves or that is not yours.

## How they are checked

- Tests look in the code for anything that could send on CAN, and try every method of the API from the network.
- There are safety tests that block a version if they fail, without exceptions. **The one that proves with instruments that an adapter is silent on CAN has not been done yet.** Until then, do not use it on a machine that matters.

[Permissions and writes](../security.md) has the technical detail.
