<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Sessions

Everything Interpres does on a bus is recorded in a session: a directory with open, readable files. They live in `/var/lib/interpres/sessions`, which belongs to the daemon. Interpres never deletes one.

- If no session is open, the first operation opens an **automatic** one. It is not continued after 30 minutes without activity.
- `interpres-cli session open NAME` opens one with a name, for example for a client. It closes the automatic one.
- Only one session is open at a time, and it records the operations of every program.

The file names are in Spanish because they are part of the format.

## `sesion.toml`

```toml
format = 1
id = "20261223-093000"
name = "Bomba del cliente A"
automatic = false
state = "closed"
started = "2026-12-23T09:30:00.123456-03:00"
ended = "2026-12-23T10:02:41.000417-03:00"
time_zone = "America/Argentina/Buenos_Aires"
program_version = "0.1.0"
operations = 2
losses = 1
discarded_bytes = 0
```

What you add later, in Glossa, goes in its own table, with its date. Nothing that was recorded changes.

```toml

[notes]
name = "Bomba 2"
text = "Cable cambiado"
edited = "2026-12-24T08:00:00.000000-03:00"
```

`format` is the version of all the files. A program that finds a later version says so and leaves the session alone.

| State | Meaning |
|---|---|
| `open` | Being recorded. The counters are only updated when it is closed. |
| `closed` | Complete |
| `interrupted` | The daemon stopped suddenly. Every complete record was kept. `discarded_bytes` is the size of the incomplete last lines, if there were any. |

## `transacciones.jsonl`

One JSON object per line, in order.

```json
{"seq":1,"time":"2026-12-23T09:30:01.000210-03:00","elapsed_us":876754,"type":"operation","client":"interpres-cli (PID 4021)","bus":"mcp2221-0001/i2c","bridge":"mcp2221-0001","operation":"i2c.read","address":118,"written":"d0","result":"ok","read":"60","duration_us":1840}
{"seq":2,"time":"2026-12-23T09:30:09.114002-03:00","elapsed_us":8990546,"type":"intent","client":"interpres-cli (PID 4030)","bus":"mcp2221-0001/i2c","bridge":"mcp2221-0001","operation":"i2c.write","address":118,"written":"f427","voltage_mv":3300}
{"seq":3,"time":"2026-12-23T09:30:09.116388-03:00","elapsed_us":8992932,"type":"operation","intent":2,"client":"interpres-cli (PID 4030)","bus":"mcp2221-0001/i2c","bridge":"mcp2221-0001","operation":"i2c.write","address":118,"written":"f427","voltage_mv":3300,"result":"error","error":{"code":"no_response","message":"No response observed (No such device or address (os error 6))","errno":6},"duration_us":1902}
{"seq":4,"time":"2026-12-23T09:31:00.500000-03:00","elapsed_us":60376544,"type":"loss","source":"mcp2221-0001","reason":"bridge_disconnected","amount":null}
```

Every line has a number that starts at 1 and never skips, the time with its offset, and the microseconds since the session started. Use the second for intervals, since the wall clock can be corrected. Bytes are hexadecimal, and `address` is decimal because JSON has no hexadecimal numbers.

| Type | Meaning |
|---|---|
| `operation` | Something that was done, with its result |
| `intent` | A write that is about to happen. It reaches the disk **before** the bus is touched. |
| `data` | Bytes that a serial port received. `received` is when, and `read` has them. |
| `reception_errors` | Errors that the driver counted since the port was opened. Some bytes before this line are wrong, and nobody knows which. |
| `loss` | Data that is missing. `amount` is `null` if it cannot be known. With the reason `output_state_unknown`, a GPIO bus was disconnected while in use. With `overrun`, the computer did not read a port in time. With `disk_too_slow`, `amount` bytes or CAN frames were not recorded. |

| Result | Meaning |
|---|---|
| `ok` | The kernel confirmed it |
| `error` | It failed. `error` says why, and no bytes are recorded as read. |
| `unknown` | It may have happened or not: there was a timeout, a disconnection or a crash. Interpres never repeats it. |

Listening to a serial port starts with a `uart.monitor` operation, which has the settings and whether the driver counts errors, and ends with `uart.stop` and the reason. If the session changes meanwhile, the new one also starts with `uart.monitor`.

Listening to [Modbus](protocols/modbus.md) is the same, with `modbus.monitor` and `modbus.stop`.

Listening to CAN starts with a `can.monitor` operation and ends with `can.stop`. The first says in which file the frames are and the `time_source`: `adapter` if it measured the intervals, or `system`.

## `can0.log`

The frames of a [CAN](protocols/can.md) interface, with its name, in the format of `candump`. The date is in seconds since 1970. It only exists if something arrived, and the losses are in `transacciones.jsonl`.

## `escrituras.log`

One line for each write, with its result. It only exists if something was written.

```text
2026-12-23T09:30:09.116388-03:00 #2 client="interpres-cli (PID 4030)" mcp2221-0001/i2c i2c.write address=0x76 data=f427 voltage=3.3V result=error no_response errno=6
```

`#2` is the number of its `intent` line in `transacciones.jsonl`. The voltage is the one that the user declared. After a crash, Interpres adds the writes that were missing, as `unknown`.

## `index.json`

It is next to the sessions, and makes looking for one fast. It has nothing of its own: delete it and Interpres makes it again from the files.

## Export a session

```console
$ interpres-cli session close
$ interpres-cli session export 20261223-093000
notice: This session can contain firmware, passwords, serial numbers and other data of the client. Interpres does not remove anything. Check it before you share it.
interpres-20261223-093000.tar.zst has session 20261223-093000, with 18211 bytes.
SHA-256: 6b0f…
```

The file is a normal `tar.zst` with one directory. Its `sesion.toml` has one more table, `[files]`, with the SHA-256 of every other file.

`interpres-cli session verify FILE` checks it without extracting anything, and needs neither the daemon nor the hardware. It names the files that changed, are missing or were added. It rejects packages with links, paths outside their directory, more than 1000 files or more than 64 GiB.

**This proves integrity, not authenticity.** Whoever changes a file can also change its hash. Send the SHA-256 of the package by another way, such as a call or the printed report, so that the other person can compare it.

### Without Interpres

With the usual tools of Linux:

```bash
sha256sum interpres-20261223-093000.tar.zst     # compare it with the one you received
tar --zstd -xf interpres-20261223-093000.tar.zst
cd 20261223-093000
sed -n 's/^"\(.*\)" = "\([0-9a-f]\{64\}\)"$/\2  \1/p' sesion.toml | sha256sum -c
```

These commands do not have the limits of `session verify`. Extract a file that you do not trust in an empty directory.

## Report for a client

A report is one HTML file that any browser opens, prints or saves as PDF. It has everything inside and loads nothing from the network.

```console
$ interpres-cli session report 20261223-093000 --technician "Ana Pérez" --client "Client A" --equipment "Pump 2" --comments "The temperature is normal, see #4."
```

It also accepts an exported file instead of an identifier, and then it does not need the daemon. In Glossa, open the session and press **Report for a client…**, which also has a preview.

- **It does not diagnose.** It shows what was recorded: summary, failures, missing data, configuration, measured values, received text and writes.
- **Each value leads to its record.** `#4` is the record with `seq` 4 in `transacciones.jsonl`. The report also has the SHA-256 of the exported file. While the notes do not change, exporting the session again gives the same file.
- **Your conclusions and notes are apart**, under your name, as an opinion.
- `--language es` writes it in Spanish. The messages of errors stay in English, as they were recorded.
- `--exclude` leaves out `configuration`, `measurements`, `received`, `writes` or `records`, and can be repeated. The report says what was left out. Failures and missing data are always in it.
- Long sessions have up to 300 rows of each kind, and the first 4,000 bytes of each serial port. The report says when there is more.
- Values of known chips appear if the session has their identifier, calibration and measurement. Modbus registers appear as raw numbers, and only from complete answers.

Read it before you send it: it can have passwords and other data of the client.

## What is guaranteed

- **A write that cannot be recorded is not done.** With less than 1 MiB free, writes are rejected.
- Reads reach the disk every second and when the session is closed. A power cut can lose the last second of reads, but never the intent of a write.
