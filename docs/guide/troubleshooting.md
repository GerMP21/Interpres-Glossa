<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Troubleshooting

Look for what you see. Each error also says what to do, and has a [stable code](../errors.md).

**First, always:** is it the right adapter, is it connected, does the circuit have supply, and is GND joined?

## The program

| You see | Do this |
|---|---|
| Interpres is not running, `daemon_unavailable` | `sudo systemctl start interpres`. If it stops again, `journalctl -u interpres -n 50` says why. The usual reason is a mistake in `flags.toml`. |
| `incompatible_version` | One program is newer than the other. Update both, and restart the service. |
| `permission_denied` on a write | Nobody answered the question, or nothing could show it. In niri and similar ones, [install an agent](../security.md#who-asks-for-the-password). |
| `permission_denied` by SSH | It asks for your password also to read. Use a terminal: a scheduled task cannot answer. |
| `internal` | It is a mistake of ours. Report it with the text and what you did. |

## The adapter

| You see | Do this |
|---|---|
| `No bridges connected` | See whether `lsusb` has it. If it is not there, change the cable: many only charge. If it is, look for its numbers in [the table](../bridges.md). |
| It was connected before the installation | Disconnect it and connect it again |
| `unknown_bus` | The name changed, or the adapter left. `interpres-cli bridges` has the names of now. |
| `disconnected` | The adapter left in the middle. The last operation has no confirmed result. |
| `unsupported` | The adapter cannot do it, or the function [is off](../installation-pc.md#turn-on-what-is-off). The message says which. |
| `busy` | Another program has the bus. Close it, or the other window. On Modbus, something else spoke. |
| `degraded` | An operation is blocked in the kernel. Nothing new is sent. Disconnect the adapter and connect it again. |
| It disconnects by itself | The circuit takes too much. Use a hub with its own supply. [USB power](../bridges.md#usb-power) |
| `not_acquired` | A program used a bus before it asked for it. With Glossa or `interpres-cli` it should not happen: report it. |

## The device

| You see | Do this |
|---|---|
| `no_response` | Nothing answered. Check the address, the supply, the cable and the speed. **It does not say that the device is faulty.** |
| `timeout` | There was no result in time. If it was a write, it may have happened: look before you repeat it. |
| `bus_failure` | The message has the error of the kernel. In I2C, a line that is stuck. In Modbus, an answer that is wrong or a refusal. |
| Strange characters on a serial port | [Another speed or format](read-a-serial-console.md#if-you-see) |
| A copy of a memory that is `UNRELIABLE` | [The clip, or the rest of the board](copy-a-flash-memory.md#is-the-copy-good) |
| Only `ff` or `00` by SPI | There may be no chip, no supply, or a wrong wire |
| Only errors on CAN | [Another speed](listen-to-can.md#if-you-see) |

## Writes

| You see | Do this |
|---|---|
| `voltage_required` | Measure the circuit, and say it with `--voltage 3.3`, or **Declare…** in Glossa |
| `confirmation_required` | It is the address of a memory, or a programmer that can drive 5 V. Read the message, and repeat it with the option that it says if you are sure. |
| `not_recorded` | There is no space, or the disk fails. The message says whether something was sent. Free some space. |
| It asks for the password each time | Each command is a new program. Use the [interactive mode](../cli-syntax.md) or a [script](../scripts.md). |

## Sessions and radios

| You see | Do this |
|---|---|
| `session_open` | There is already one with a name. Close it with `interpres-cli session close`. |
| A session that is `interrupted` | The service stopped suddenly. What was complete is there. |
| Bluetooth or WiFi that cannot be used | The message says whether the radio is off, blocked or missing |
| A Bluetooth device that does not appear | It can be asleep, or connected to a phone |
| Nothing arrives by UDP or TCP | The firewall. Interpres does not change it |

## Glossa

| You see | Do this |
|---|---|
| An empty window, or drawing errors | `glossa --renderer cairo` |
| A function that does not appear | **Settings** says whether it is off |

## To report a problem

Write what you did, what you saw, the code, the model of the adapter and the version, which `interpres-cli status` says. **Do not attach a session** without looking at it: it can have private data.
