<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Interpres API

Interpres publishes its API on the D-Bus system bus. Rust programs should use `interpres_api::Client`, which checks versions and errors.

| | |
|---|---|
| Bus name | `eco.interpres` |
| Object | `/eco/interpres` |
| Interface | `eco.interpres.Daemon` |

The name is provisional until the project has a domain.

## Version

```bash
busctl --system call eco.interpres /eco/interpres eco.interpres.Daemon GetApiVersion
```

```
qq 1 0
```

The two numbers are the major and minor version of the API, not of the program. **Call this first, and stop if the major version is not the one you were written for.** This method will keep its form in every version. From the first release, changing the fields of any other type raises the major version.

## Capabilities

```bash
busctl --system call eco.interpres /eco/interpres eco.interpres.Daemon GetCapabilities
```

```
(qq)sa(sss)a(ss) 1 0 "0.1.0-dev" 0 7 "usb_bridges" "on" "logic_analyzer" "not_compiled" "ble" "not_compiled" "ch347" "not_compiled" "net_api" "not_compiled" "can_listen" "off" "modbus_read" "off"
```

In order: API version, program version, buses (identifier, protocol and kernel name) and flags (name and state). Here no bridge is connected.

| Flag state | Meaning |
|---|---|
| `on` | Available |
| `off` | In the program, but disabled |
| `not_compiled` | Not in this program; the configuration cannot enable it |

Flags are read from `/etc/interpres/flags.toml` when the daemon starts. A missing file or flag means the default. An unknown name or an invalid value stops the daemon with an error that names it.

## Bridges

```bash
busctl --system call eco.interpres /eco/interpres eco.interpres.Daemon GetBridges
```

```
a(sssssa(sss)a(sss)) 0
```

For each [bridge](bridges.md): identifier, model, USB identifier, serial number (empty if it has none), port, buses and limits (name, value and source).

The `BridgeChanged` signal carries `connected`, `changed` or `disconnected`, followed by the complete bridge. To miss nothing, subscribe before calling `GetBridges`.

## Using a bus

A client must acquire a bus before operating it, and only one can have it at a time.

| Method | Effect |
|---|---|
| `AcquireBus(s)` | Takes the bus. Fails with `busy` and the name of the program that has it. |
| `ReleaseBus(s)` | Gives it back. This also happens when the client leaves D-Bus or the bridge is disconnected. |
| `DeclareVoltage(su)` | Declares the voltage of the circuit, 3300 or 5000 mV, until the bus is released. On a serial port, 12000 means RS-232 levels and 485 means RS-485. [Writes need it](security.md#what-every-write-needs). Returns the declared and measured voltages (0 if not measured) and a warning. |
| `GetBusStatus()` | State of every bus: `free`, `in_use` or `degraded`, and the program that has it |

Every operation has a time limit. If it expires, the bus becomes `degraded` and accepts nothing else until the kernel returns or the bridge is disconnected. The other buses keep working. **A timeout means that the outcome is unknown: Interpres never repeats the operation.**

## I2C

The `eco.interpres.I2c` interface, on the same object, operates [I2C](protocols/i2c.md) buses that the caller acquired.

| Method | Arguments | Result |
|---|---|---|
| `Scan` | Bus | Addresses that answered, are used by the kernel, failed, were not tested and were probed by reading; and notes for the user |
| `Read` | Bus, and address, register, size of the register in bytes (0, 1 or 2), length and clock (0 for the bridge's own) | Bytes, and `raw` or `smbus` |
| `Transfer` | Bus, and address, messages, clock and whether a memory may be changed. Each message has bytes to write or a number of bytes to read. | Bytes, and `raw` or `smbus` |

A transfer with a message that writes needs a declared voltage, and may wait up to 120 s for the user's confirmation, so use a longer timeout.

## GPIO

The `eco.interpres.Gpio` interface operates [GPIO](protocols/gpio.md) buses that the caller acquired.

| Method | Arguments | Result |
|---|---|---|
| `Lines` | Bus | Number, name, direction (`input` or `output`) and user of each line |
| `Get` | Bus and line | Whether it is high |
| `Set` | Bus, line and whether it must be high | Nothing. The line is an output until the caller releases the bus or leaves D-Bus. It is a write, so it needs a voltage and a confirmation. |
| `WatchEdges` | Bus and line | Always `unsupported`, with the reason: no known bridge can announce edges |

If an output cannot be returned to input, `ReleaseBus` fails with the reason, but the bus is released.

## ADC

The `eco.interpres.Adc` interface has one method, `Read`, with the bus, the channel and the reference in millivolts that the user declares (0 for none). It returns the channel, the raw value and its maximum, whether the scale is known, the scale and the voltage in millivolts, the reference, whether it is saturated and notes for the user. **Ignore the scale and the voltage if the scale is not known.**

## UART

The `eco.interpres.Uart` interface operates [serial ports](protocols/uart.md) that the caller acquired.

| Method | Arguments | Result |
|---|---|---|
| `Monitor` | Bus, and speed, data bits, parity (`none`, `even` or `odd`) and stop bits | The speed that the driver uses, whether it counts reception errors and whether DTR and RTS were deactivated; and a socket with the [live data](stream.md) from the first byte |
| `Detect` | Bus, speeds (none for the usual ones) and seconds, 120 at most | The speed to propose (0 if undecided), the candidates with their confidence, format, evidence and first bytes, and the speeds that the driver refused |
| `Send` | Bus and bytes, 4096 at most | Nothing. It is a write, so it needs a level and a confirmation. |

`Monitor` and `Detect` send nothing. `Monitor` lasts until the caller releases the bus or leaves D-Bus. `Send` needs it. To change the settings, release the bus first.

## Modbus

The `eco.interpres.Modbus` interface listens to [Modbus RTU](protocols/modbus.md) on serial ports that the caller acquired. The `modbus_read` flag must be on. `Monitor` has the same arguments and result as the one of `eco.interpres.Uart`, but the port is opened without permission to write. The client separates the frames.

| Method | Description |
|---|---|
| `StartReading(s(uyyy)u)` | Listens for the given seconds, from 10 to 600, without permission to write. Fails with `busy` if anything arrives. Then asks the user to confirm, and leaves the port ready to send requests that read. The voltage must be declared. |
| `Read(s(yyqqu))` | Asks a device: its address, function 1 to 4, first address, count and milliseconds to wait. Returns registers or bits. Any other function is `unsupported`, and nothing is sent. The request is sent once. |

If another master speaks, `Read` returns `busy`, the port is closed and `StartReading` is needed again.

## CAN

The `eco.interpres.Can` interface listens to [CAN buses](protocols/can.md) that the caller acquired. It has no method to send, and the `can_listen` flag must be on.

| Method | Arguments | Result |
|---|---|---|
| `Monitor` | Bus and speed in bits per second | The name of the interface, the speed that the adapter uses, the source of the time (`adapter` or `system`) and a safety reminder the first time in each session; and a socket with the [live data](stream.md) |
| `GetStatistics` | Bus | Frames, errors, losses and the activity of each identifier since the last capture of that bus started |

`Monitor` lasts until the caller releases the bus or leaves D-Bus, and then the interface goes down.

## Live data

`Subscribe`, of the `eco.interpres.Stream` interface, takes a bus that some client captures and returns a socket. [Live data](stream.md) describes its format.

## Sessions

`OpenSession(s)`, `CloseSession()` and `GetSessions()` control the [sessions](sessions.md). Each one returns sessions: identifier, name, state, start, end, operations and losses.

`FindSessions` takes a filter with five texts: part of a name, note or identifier; part of a bridge; part of a bus; and the first and last day, such as `2026-12-23`. An empty one accepts everything. For each session it returns what the others do, plus the notes of the user, the bridges and buses, how many writes and failures it has, its seconds, why data is missing, the incomplete bytes that a crash left and why its records cannot be read.

`GetSessionRecords(stus)` returns up to 500 lines of `transacciones.jsonl` that follow a number. The last argument is `all`, `writes` or `problems`.

`AnnotateSession(sss)` replaces the name and the notes that the user adds to a session. It does not change what was recorded.

`ExportSession(sh)` writes a session that is not open to a file that the caller created, as a [package](sessions.md#export-a-session). It returns the SHA-256 of the file and its size. If it fails, the file is not complete.

## All methods

```bash
busctl --system introspect eco.interpres /eco/interpres eco.interpres.Daemon
busctl --system introspect eco.interpres /eco/interpres eco.interpres.I2c
busctl --system introspect eco.interpres /eco/interpres eco.interpres.Gpio
busctl --system introspect eco.interpres /eco/interpres eco.interpres.Adc
busctl --system introspect eco.interpres /eco/interpres eco.interpres.Stream
busctl --system introspect eco.interpres /eco/interpres eco.interpres.Uart
```

## Errors

See [Errors](errors.md).
