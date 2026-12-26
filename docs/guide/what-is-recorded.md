<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# What is recorded

Everything that Interpres does with a bus, a radio or the network, whether you ask for it or not. A record that depends on remembering to press a button is missing when it matters.

## A session

It is a folder with normal files. If none is open, the first operation opens one by itself. For a job, give it a name first:

```bash
interpres-cli session open "Pump 2, client A"
```

| In it | For example |
|---|---|
| Each operation, with its time and its result | Read 1 byte of `0x76`: `60` |
| Each write, before and after it is done | |
| What failed, with the exact error | No response at `0x42` |
| What was lost, with its number | 12 frames lost |
| With what it was recorded | Computer, version, adapters with their serial numbers, settings |
| Large files | Copies of memories, captures of signals, CAN frames |

The files are open: text, or formats that other programs read. The [format](../session-format/README.md) is published, so nobody depends on us to read a session.

## What is not recorded

- Your password.
- A voltage that nobody declared. Interpres does not guess it.
- What you decode from a file, since it uses no equipment.
- Bluetooth keys and pairing messages.

## Be careful with it

**A session can have private data**: passwords that a console showed, the firmware of a device, serial numbers, or the names of the WiFi networks and Bluetooth devices nearby, which can say where you were. Nothing is removed by itself. Look at it before you share it.

## Where it is, and for how long

In `/var/lib/interpres/sessions`, on your computer. It is not sent anywhere. Interpres never deletes a session, and the applications cannot either.

To give it to somebody, [export it](../sessions.md#export-a-session). The file has the SHA-256 of each part, so both can check that it did not change. That proves that it is whole, not who made it.

[Sessions and reports](../sessions.md) has every detail.
