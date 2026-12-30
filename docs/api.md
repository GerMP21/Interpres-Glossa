<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Interpres API

Interpres publishes its API on the D-Bus system bus. Rust programs should use `interpres_client::Client`, which checks versions and errors.

| | |
|---|---|
| Bus name | `eco.interpres` |
| Object of the daemon | `/eco/interpres`, with the interface `eco.interpres.Daemon` |
| Object of each bus | `/eco/interpres/Bus/…`, with `eco.interpres.Bus` and the interfaces of its protocol |

The name is provisional until the project has a domain.

The path of a bus is its identifier, where every character that is not a letter or a digit is `_` and its hexadecimal code. `mcp2221-0001/i2c` is `/eco/interpres/Bus/mcp2221_2d0001_2fi2c`. In Rust, `interpres_client::bus_path` writes it.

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
(qq)sa(sssssa(sss)a(sss))a(sssu)a(ss)a(ussuas) 1 0 "0.1.0-dev" 0 0 13 "usb_bridges" "on" "logic_analyzer" "on" "ble" "on" "ble_capture" "off" "ch347" "off" "pico" "off" "net_api" "off" "can_listen" "off" "modbus_read" "off" "ir" "off" "radio_spectrum" "off" "radio_sensors" "off" "lora_sensors" "off" 0
```

In order: API version, program version, [bridges](#bridges) with their buses and limits, the [state of each bus](#using-a-bus), flags (name and state), and the last 20 [USB power problems](#usb-power). Here no bridge is connected.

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

## USB power

The `PowerWarned` signal of `eco.interpres.Daemon` says that the kernel [reported overcurrent](bridges.md#usb-power) in a USB port since the last time. It carries a number that grows with each one, the time, the port, how many events, and the bridges in the same hub. Any of them may be affected; none is known to be the cause.

`GetCapabilities` returns the last ones, for a client that connects later.

## Using a bus

Each bus has an object while its bridge is connected. It only has the interfaces of its protocol, so asking for a CAN bus to write to I2C is not possible. Calling a bus that is not connected returns `org.freedesktop.DBus.Error.UnknownObject`: check the connection.

A client must acquire a bus before operating it, and only one can have it at a time. These are the methods of `eco.interpres.Bus`:

| Method | Effect |
|---|---|
| `Acquire()` | Takes the bus. Fails with `busy` and the name of the program that has it. |
| `Release()` | Gives it back. This also happens when the client leaves D-Bus or the bridge is disconnected. |
| `DeclareVoltage(u)` | Declares the voltage of the circuit, 3300 or 5000 mV, until the bus is released. One that the bridge is known not to support is refused, and the one declared before is forgotten. On a serial port, 12000 means RS-232 levels and 485 means RS-485. [Writes need it](security.md#what-every-write-needs). Returns the declared and measured voltages (0 if not measured) and a warning. |
| `GetStatus()` | Its identifier; `free`, `in_use` or `degraded`; the program that has it; and the declared voltage, or 0 |

```bash
busctl --system call eco.interpres /eco/interpres/Bus/mcp2221_2d0001_2fi2c eco.interpres.Bus GetStatus
```

```
sssu "mcp2221-0001/i2c" "free" "" 0
```

The `StateChanged` signal of each bus carries the same as `GetStatus` whenever any of it changes, within two seconds. To miss nothing, subscribe before asking. `GetBusStatus`, of `eco.interpres.Daemon`, returns the state of every bus at once.

Every operation has a time limit. If it expires, the bus becomes `degraded` and accepts nothing else until the kernel returns or the bridge is disconnected. The other buses keep working. **A timeout means that the outcome is unknown: Interpres never repeats the operation.**

## I2C

The `eco.interpres.I2c` interface operates [I2C](protocols/i2c.md) buses that the caller acquired.

| Method | Arguments | Result |
|---|---|---|
| `Scan` | None | Addresses that answered, are used by the kernel, failed, were not tested and were probed by reading; and notes for the user |
| `Read` | Address, register, size of the register in bytes (0, 1 or 2), length and clock (0 for the bridge's own) | Bytes, and `raw` or `smbus` |
| `DeclareChip` | Address, name of a chip, and its settings as texts by name | Nothing. It sends nothing, and only records what the user says that is there, so that a [report](sessions.md) can explain the reads that follow. |
| `DeclareLoop` | Address and input of a chip, settings as texts by name, and whether it corrects the readings before it | Nothing. It is the same as the one of `eco.interpres.Adc`, for an ADS1115. |
| `Transfer` | Address, messages, clock and whether a memory may be changed. Each message has bytes to write or a number of bytes to read. | Bytes, and `raw` or `smbus` |

A transfer with a message that writes needs a declared voltage, and may wait up to 120 s for the user's confirmation, so use a longer timeout.

## SPI

The `eco.interpres.Spi` interface operates [SPI](protocols/spi.md) buses that the caller acquired.

| Method | Arguments | Result |
|---|---|---|
| `Transfer` | Bytes to send, mode (0 to 3), highest clock in Hz (0 for the bridge's own) whether CS is active high and whether the user measured the signals, which a CH341A requires | The same number of bytes, received meanwhile; the clock that was requested and the one that the driver accepted (0 if it does not say); and `unmeasured`, because nobody measured the real one |

**Every transfer is a write,** since the daemon cannot know what a byte means for the chip. It needs a declared voltage, and may wait up to 120 s for the user's confirmation. A result does not prove that a chip answered.

### Flash memories

The `eco.interpres.Flash` interface is on the same objects. It cannot erase or program. Its settings are the highest clock in Hz (0 for the bridge's own) and whether the user measured the signals.

| Method | Arguments | Result |
|---|---|---|
| `Identify` | Settings | The three bytes of the JEDEC ID; manufacturer and name, empty if they are not known; capacity in bytes (0 if it is not known) and where it comes from (`sfdp`, `datasheet` or `unknown`); whether the parameters of the memory were `found`, `missing` or `damaged`; the command that reads all of it (0 if none is known); and whether it was busy |
| `Dump` | Settings, capacity that the user declares (0 for none) and whether to read only once | When it ends, which can take hours: session, file, identity, capacity and where it comes from, which can be `user`; valid bytes; SHA-256; comparison (`identical`, `different` or `not_done`); address of the first difference and how many there are; and what went wrong and what to do, or empty |
| `GetProgress` | None | Capacity, bytes that were read and bytes that were compared. All 0 if there is no copy. |
| `Stop` | None | Nothing, once the copy is recorded |

Both `Identify` and `Dump` need a declared voltage, and may wait for the confirmation of the first write of the session. **A partial or unreliable copy is a result, not an error:** compare the valid bytes with the capacity, and read the comparison. During a copy, the bus rejects anything else with `busy`, and the session cannot be closed. Releasing the bus or leaving D-Bus stops it.

## Logic analyzer

The `eco.interpres.Logic` interface operates [logic analyzers](protocols/logic-analyzer.md) that the caller acquired. They only listen, so nothing needs a confirmation.

| Method | Arguments | Result |
|---|---|---|
| `Describe` | None | Model; names of its channels; rates in Hz, empty if it has a range; lowest rate, highest rate and step (0 with a list); the program that uses it; bytes that fit in its memory, or 0 if it sends them during the capture; and whether it has triggers. The first time it takes some seconds, because the analyzer receives its firmware. |
| `Capture` | Names of the channels (empty for all), rate in Hz, number of samples, trigger (list of channel and whether it is high, or empty), percentage from before it and seconds to wait, or 0 for 30 | When it ends: session, file, rate, channels, samples that were requested, samples in the file, SHA-256, and what went wrong and what to do, or empty |
| `GetProgress` | None | Samples that were requested and that arrived. Both 0 if there is no capture. |
| `Stop` | None | Nothing, once the capture is recorded |

`Capture` needs a declared voltage, since a higher one destroys the analyzer. **An incomplete capture is a result, not an error:** compare both numbers of samples. It is an error only if nothing arrived.

An analyzer with a memory sends nothing until it ends, so `GetProgress` stays at 0. A sample takes a byte for each group of eight channels, so it fits fewer samples with channels of both groups. **A trigger is a level, not an edge:** if it is already there, the capture starts at once. If nothing arrives in time, the error is `no_response`, and nobody can know whether the levels did not happen or the capture failed.

During a capture the session cannot be closed. Releasing the bus or leaving D-Bus stops it.

## Radio

`eco.interpres.Radio`, on the buses that end in `/radio`, measures the levels of a range, or hears radio sensors, with a [receiver](protocols/radio.md) that the caller acquired. It only receives, so nothing needs a voltage or a confirmation. It rejects everything while there are two receivers. `Capture` and `GetResult` need the flag `radio_spectrum`; `Receive`, `Choose` and `GetSensors` need `radio_sensors`; the others need any of them.

| Method | Arguments | Result |
|---|---|---|
| `Describe` | None | Tuner, list of ranges in hertz that it usually reaches, gains in tenths of a decibel, program and SHA-256 of the program. An empty list means that the ranges of that tuner are not known. |
| `Capture` | Start and end of the range in hertz, largest distance between two levels, whether the gain is automatic, the gain in tenths of a decibel, seconds | Session, file, the receiver, seconds between two sweeps, and a socket with the [live data](stream.md) |
| `GetResult` | None | How the last one ended: session, file, receiver, request, sweeps, sweeps that were cut, sweeps that the disk had no time for, whether it is complete, usual level, the frequencies that stood out, SHA-256, and the problem with what to do |
| `Receive` | Frequency in hertz, whether the gain is automatic, the gain in tenths of a decibel, seconds, and the sensors to save from the start: list of model, identifier and channel, which are empty if the sensor sends none | Session, file, the receiver, and a socket with the [live data](stream.md) |
| `Choose` | Model, identifier and channel of a sensor, and whether to save it | Nothing. Its messages are saved or not from then on, and the choice is recorded. |
| `GetSensors` | None | How the last reception ended: session, file, receiver, request, the saved sensors with their first, last, lowest and highest values, messages that were saved, of sensors that nobody chose, of what is not a sensor, not understood and not stored, whether it is complete, SHA-256, and the problem with what to do |
| `Stop` | None | Nothing, once it is recorded |

- A range has from 100 kHz to 100 MHz, in 10 to 4096 parts of 500 Hz to 100 kHz, for up to one hour. The tuner must reach all of it.
- **The levels are relative decibels that nothing calibrated.** Never show them as dBm.
- A reception of sensors lasts up to 24 hours, and saves up to 64 of them. **Only the caller sees the ones that nobody chose.** Whoever subscribes to the bus, also through the network, gets the messages of the chosen ones.
- The socket ends with the capture. **An incomplete one is a result, not an error:** look at `GetResult` or `GetSensors`.
- Say that the receiver can have produced a frequency if it is marked, and never that nothing transmits. A sensor that is not heard can be working.
- Releasing the bus or leaving D-Bus stops it. Meanwhile the session cannot be closed.

## LoRa

`eco.interpres.Lora`, on the buses of serial ports, receives what the nodes of a Meshtastic mesh measure, through a [board](protocols/lora.md) that is connected to the port and that the caller acquired. It is disabled unless the flag `lora_sensors` is on, and it needs the program `interpres-lora-reader`.

| Method | Arguments | Result |
|---|---|---|
| `Describe` | None | What the board says about itself: its identifier, firmware, role, region, preset, width in kilohertz, spread factor, coding rate, slot, frequency in megahertz, and whether it transmits: `on`, `off` or `unknown`. A text is empty and a number is 0 if it did not say it. The port is free afterwards. |
| `Receive` | Seconds, and identifiers of the nodes to save from the start | Session, file, the board, and a socket with the [live data](stream.md) |
| `Choose` | Identifier of a node, such as `!a1b2c3d4`, and whether to save it | Nothing. Its messages are saved or not from then on, and the choice is recorded. |
| `GetResult` | None | How the last reception ended: session, file, board, request, the saved nodes with their first, last, lowest and highest values, messages that were saved, of nodes that nobody chose, of something else, damaged and not stored, whether it is complete, SHA-256, and the problem with what to do |
| `Stop` | None | Nothing, once it is recorded |

- **`Describe` and `Receive` send a few bytes through the port to ask for the state,** so tell the user to choose the port of the board. They need no voltage and no confirmation, because nothing in the board changes. They are recorded before being sent, and never repeated. If nothing answers as a board in 20 seconds, the error is `no_response`.
- **Nothing makes the board transmit, and nothing prevents it.** If `transmission` is `on`, say that the board transmits by itself.
- A reception lasts up to 24 hours, and saves up to 64 nodes. **Only the caller sees the ones that nobody chose.** Whoever subscribes to the bus, also through the network, gets the messages of the chosen ones.
- It ends if the board restarts or is disconnected. **An incomplete one is a result, not an error:** look at `GetResult`.
- Say that the signal is the one of the last node if `hops` is not 0, and that a node was not heard, never that it is off.
- Releasing the bus or leaving D-Bus stops it. Meanwhile the session cannot be closed.

## GPIO

The `eco.interpres.Gpio` interface operates [GPIO](protocols/gpio.md) buses that the caller acquired.

| Method | Arguments | Result |
|---|---|---|
| `Lines` | None | Number, name, direction (`input` or `output`) and user of each line |
| `Get` | Line | Whether it is high |
| `Set` | Line and whether it must be high | Nothing. The line is an output until the caller releases the bus or leaves D-Bus. It is a write, so it needs a voltage and a confirmation. |
| `CheckEdges` | None | Nothing if the bridge announces edges, or `unsupported` with the reason. It does not need the bus. |
| `WatchEdges` | Lines, up to 64, and which edges: `rising`, `falling` or `both` | The session and the name of its file, and the [socket](stream.md) with every edge. The lines are inputs meanwhile. |
| `StopEdges` | None | Nothing, once everything is recorded. The outputs of the caller stay. |

A line that the bridge needs for something else appears as used, with who has it, and `Get`, `Set` and `WatchEdges` answer `unsupported`.

- `WatchEdges` also answers `unsupported` for a line that is an output of the caller, since watching would release it, and for a bridge that cannot say that it lost some edges. Read a line periodically with `Get` instead, and never call those changes edges.
- **There are three losses, and none is hidden:** the edges that Linux dropped, how many times the bridge had no room, without how many edges, and what a slow client did not receive.
- **A bridge says that it lost some only with the next edge.** Say that the last ones may be missing.
- The times are when each edge reached the computer. **Never calculate a frequency or the length of a pulse with them.**
- Releasing the bus or leaving D-Bus also stops it. Meanwhile the session cannot be closed.

If an output cannot be returned to input, `Release` fails with the reason, but the bus is released.

## ADC

The `eco.interpres.Adc` interface has three methods. `Channels` lists the numbers of the channels, without reading them. `DeclareLoop(channel, settings, corrects)` records what the user knows about a [loop of 4 to 20 mA](protocols/current-loop.md) that a channel measures, as texts by name, and reads nothing. `Read` has the channel and the reference in millivolts that the user declares (0 for none). The reference must be one that the bridge can have. It returns the channel, the raw value with its minimum and its maximum, whether the scale is known, the scale and the voltage in millivolts, the reference, whether it is saturated and notes for the user. **Ignore the scale and the voltage if the scale is not known.** A raw value that the converter of the bridge cannot give is an error.

## Infrared

`eco.interpres.Infrared`, on the buses that end in `/ir`. It is disabled unless the flag `ir` is on.

- `Describe` says whether the device receives, sends or both.
- `Record` takes the seconds to wait, from 1 to 30, and returns the first code: `times_us`, microseconds of light and of darkness in turn, `carrier_hz`, 0 if it was not measured, and `complete` with its `reason`. If nothing arrives, the error is `NoResponse`. It sends nothing.
- `Send` takes a code like that one and sends it once, after a confirmation. It needs no voltage. It rejects an incomplete code, more than 1023 times or 1 s, and a carrier out of 20 to 60 kHz. With `carrier_hz` 0 it uses 38 kHz.

## 1-Wire

`eco.interpres.OneWire`, on the buses that end in `/onewire`.

- `Describe` says whether the bus is `on`, the file `switch` where the administrator turns it on, and the `problem` that prevents its use, if any. It sends nothing to the bus.
- `Search` returns the `devices` that answered, each with its `number`, its `family`, whether the CRC of its number is `valid`, and its `model` if it can be read. An empty list means that no response was observed. If the search cannot end, for example because a device leaves in the middle, it is an error and not a shorter list.
- `Measure` takes the number of a DS18B20, such as `28-0403020164ff`, and returns its temperature in `celsius`, its `resolution_bits`, whether the value `may_be_initial`, and the 9 bytes of its `memory`. It takes almost a second. A doubtful answer is an error, never a temperature.

`Search` and `Measure` send commands, so they need a declared voltage and a confirmation, and they are recorded before being sent. Nothing is tried again after a failure.

## PWM

`eco.interpres.Pwm`, on the buses that end in `/pwm`. Every time is in nanoseconds.

- `Describe` returns the channels, each with its `pin`, the ones that it `shares_period_with`, and whether the caller has it `on`, with its `period_ns` and its `pulse_ns`.
- `Round` takes a channel, a period and a pulse, and returns the signal that the bridge would make. The pin does not change. **Show it to the user before `Set`, with the warning that the signal goes on while the computer sleeps.**
- `Set` takes the same, needs a declared voltage and a confirmation, and is recorded before it is sent. It starts or changes the signal and returns what the driver announces. If it fails, the channel is released.
- `Release` stops the signal of a channel. Its pin is an input again. Releasing the bus or leaving stops all of them.

Channels that share their period only accept the same one, and the error names the other channel. A bus appears only if Linux gives `/dev/pwmchipN`, because with it the kernel stops the signals if the service dies.

## UART

The `eco.interpres.Uart` interface operates [serial ports](protocols/uart.md) that the caller acquired.

| Method | Arguments | Result |
|---|---|---|
| `Monitor` | Speed, data bits, parity (`none`, `even` or `odd`) and stop bits | The speed that the driver uses, whether it counts reception errors and whether DTR and RTS were deactivated; and a socket with the [live data](stream.md) from the first byte |
| `Detect` | Speeds (none for the usual ones) and seconds, 120 at most | The speed to propose (0 if undecided), the candidates with their confidence, format, evidence and first bytes, and the speeds that the driver refused |
| `Send` | Bytes, 4096 at most | Nothing. It is a write, so it needs a level and a confirmation. |

`Monitor` and `Detect` send nothing. `Monitor` lasts until the caller releases the bus or leaves D-Bus. `Send` needs it. To change the settings, release the bus first.

## Modbus

The `eco.interpres.Modbus` interface listens to [Modbus RTU](protocols/modbus.md) on serial ports that the caller acquired. The `modbus_read` flag must be on. `Monitor` has the same arguments and result as the one of `eco.interpres.Uart`, but the port is opened without permission to write. The client separates the frames.

| Method | Description |
|---|---|
| `StartReading((uyyy)u)` | Listens for the given seconds, from 10 to 600, without permission to write. Fails with `busy` if anything arrives. Then asks the user to confirm, and leaves the port ready to send requests that read. The voltage must be declared. |
| `Read((yyqqu))` | Asks a device: its address, function 1 to 4, first address, count and milliseconds to wait. Returns registers or bits. Any other function is `unsupported`, and nothing is sent. The request is sent once. |

If another master speaks, `Read` returns `busy`, the port is closed and `StartReading` is needed again.

## Modbus over the network

The `eco.interpres.ModbusTcp` interface, in the object `/eco/interpres/Network`, reads [one device of the network](protocols/modbus.md#read-over-the-network). The `modbus_read` flag must be on. It has no method to write, to listen or to look for devices.

| Method | Arguments | Result |
|---|---|---|
| `Connect` | Address or name, with a port if it is not 502, and unit: 255, or from 0 to 247 behind a gateway | The bus, the address that is used and the unit. It always asks the user first, with [its own permission](security.md#who-can-do-what). `busy` if another client has that address and port. |
| `Read` | Bus, and the same request as in `eco.interpres.Modbus`, where the address of the device is the unit that was confirmed | Registers or bits. The same registers can be read once per second, and sooner is `unsupported`. |
| `Close` | Bus | Nothing |

The connection also ends when the caller leaves D-Bus, and after any error of `Read` except `bus_failure`, with which the device refused, `unsupported` and `permission_denied`, with which nothing was sent.

## CAN

The `eco.interpres.Can` interface listens to [CAN buses](protocols/can.md) that the caller acquired. It has no method to send, and the `can_listen` flag must be on.

| Method | Arguments | Result |
|---|---|---|
| `Monitor` | Speed in bits per second | The name of the interface, the speed that the adapter uses, the source of the time (`adapter` or `system`) and a safety reminder the first time in each session; and a socket with the [live data](stream.md) |
| `GetStatistics` | None | Frames, errors, losses and the activity of each identifier since the last capture of that bus started |

`Monitor` lasts until the caller releases the bus or leaves D-Bus, and then the interface goes down.

## Bluetooth Low Energy

The `eco.interpres.Ble` interface, in the object `/eco/interpres/Ble`, uses the [Bluetooth radio](protocols/ble.md) of the computer through BlueZ. It has no method to write to a device or to turn the radio on. Its buses are not acquired: several programs can scan at the same time, but each device has one client.

| Method | Arguments | Result |
|---|---|---|
| `GetRadio` | None | Bus; state: `on`, `off`, `blocked`, `missing` or `no_service`; what to do; and whether it is scanning |
| `StartScan` | None | Nothing. Asking again changes nothing. |
| `GetDevices` | None | The radio and the devices that this scan heard. The signal means nothing if the next field is false. |
| `StopScan` | None | The same, for the last time. Then the session has it. |
| `Connect` | Address | Services with their characteristics, once the device says them. It must have been heard since the daemon started, or be connected already. |
| `Disconnect` | Address | Nothing. A connection that another program made stays. |
| `Read` | Address, handle | Bytes |
| `Subscribe` | Address, handle | Socket with one record for each notification, as [live data](stream.md). It writes the descriptor of the device that starts them. |
| `Unsubscribe` | Address, handle | Nothing, once everything is recorded |
| `CaptureTraffic` | Address, seconds from 1 to 3600 | Answers when it ends: session, file, address, totals, SHA-256, whether the device was already connected, why it ended (`stopped`, `time`, `size` or `failed`), and what failed with what to do. One that failed in the middle is an answer too. |
| `GetTraffic` | None | Address of the capture in progress, of any client, or empty; whether it started, seconds, and the packets saved, of others, with keys and lost |
| `StopTraffic` | None | Nothing, once it is recorded |

`StartScan`, `Connect`, `Subscribe` and `CaptureTraffic` need the `eco.interpres.read` permission. Leaving D-Bus ends the scan, the subscriptions, the capture and the connections. `CaptureTraffic` needs the flag `ble_capture` too.

## WiFi

The `eco.interpres.Wifi` interface, in the object `/eco/interpres/Wifi`, observes [WiFi networks](protocols/wifi.md) through NetworkManager. It has no method to connect or to change anything.

| Method | Arguments | Result |
|---|---|---|
| `GetStatus` | None | Each WiFi interface: bus, name, state of its radio, what to do, whether it is connected, its access point and the speed in kbit/s. Without interfaces, one without a name says why. |
| `Scan` | Interface, or empty for the first one | Interface, whether there was a new scan, why not, and the access points from the strongest |
| `ReadSignal` | Interface, and BSSID or empty for the connected one | The access point. `no_response` if it is not heard. |

`Scan` and `ReadSignal` need the `eco.interpres.read` permission and are recorded. A signal in dBm means nothing if `signal_known` is false.

## Network messages

The `eco.interpres.Network` interface, in the object `/eco/interpres/Network`, exchanges [UDP and TCP messages](protocols/network.md). It opens only what the caller asks for, and closes it when the caller leaves.

| Method | Arguments | Result |
|---|---|---|
| `ListenUdp`, `ListenTcp` | Address of this computer, interface, or empty for all; and port, or 0 so that the system chooses | Port (bus, local address, and addresses where it can be reached) and a socket with [live data](stream.md) |
| `ConnectTcp` | Address and port, such as `192.168.1.50:23` | The same |
| `Send` | Bus, destination (empty in a connection) and bytes | How many bytes the system took, which does not mean that they arrived |
| `Close` | Bus | Nothing, once everything is recorded |

Opening needs the `eco.interpres.read` permission, and `Send` needs `eco.interpres.write`, as any other write. It needs no voltage. Names of devices are not looked up.

## Remote access

The `eco.interpres.Sharing` interface, in the object `/eco/interpres/Sharing`, shows this computer to [another one](remote-access.md), which can only look.

| Method | Arguments | Result |
|---|---|---|
| `Start` | Interface, port or 0, minutes, and a session or empty for the active ones | State, and the only copy of the code |
| `GetPlaces` | None | Interfaces that `Start` accepts now, each with its address and whether it is a tunnel |
| `Invite` | Minutes | Another code, for another computer |
| `Revoke` | Number of a code | Nothing. Its connection is closed. |
| `Stop` | None | Nothing. Every connection is closed. |
| `GetState` | None | Whether it is shared, address, interface, whether it is a tunnel, session, codes (number, end, address that uses it and since when) and refused connections |

The `StateChanged` signal has the same state, and never a code. It ends when the program that called `Start` leaves. All except `GetState` and `GetPlaces` need the `eco.interpres.read` permission.

## Live data

`Subscribe`, of the `eco.interpres.Stream` interface of serial, CAN, radio and GPIO buses, returns a socket with what some client captures there. [Live data](stream.md) describes its format.

## Sessions

`OpenSession(s)`, `CloseSession()` and `GetSessions()` control the [sessions](sessions.md). Each one returns sessions: identifier, name, state, start, end, operations and losses.

`FindSessions` takes a filter with five texts: part of a name, note or identifier; part of a bridge; part of a bus; and the first and last day, such as `2026-12-23`. An empty one accepts everything. For each session it returns what the others do, plus the notes of the user, the bridges and buses, how many writes and failures it has, its seconds, why data is missing, the incomplete bytes that a crash left and why its records cannot be read.

`GetSessionMetadata(s)` returns the text of `sesion.toml`, which says with what computer, bridges, buses, settings and flags the session was recorded. The counters of an open session are only stored when it is closed.

`GetSessionRecords(stus)` returns up to 500 lines of `transacciones.jsonl` that follow a number. The last argument is `all`, `writes` or `problems`.

`AnnotateSession(sss)` replaces the name and the notes that the user adds to a session. It does not change what was recorded.

`ExportSession(sh)` writes a session that is not open to a file that the caller created, as a [package](sessions.md#export-a-session). It returns the SHA-256 of the file and its size. If it fails, the file is not complete.

`OpenCapture(ss)` receives a session and a name such as `captura-1.sr`, and returns a descriptor to read that file. The session can be open. The file of a capture that has not ended is not valid yet.

## All methods

```bash
busctl --system introspect eco.interpres /eco/interpres eco.interpres.Daemon
busctl --system introspect eco.interpres /eco/interpres/Bus/mcp2221_2d0001_2fi2c
busctl --system introspect eco.interpres /eco/interpres/Bus/mcp2221_2d0001_2fuart0
```

## Errors

See [Errors](errors.md).
