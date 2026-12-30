<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Sessions

Everything Interpres does on a bus is recorded in a session: a directory with open, readable files. They live in `/var/lib/interpres/sessions`, which belongs to the daemon. Interpres never deletes one.

- If no session is open, the first operation opens an **automatic** one. It is not continued after 30 minutes without activity.
- `interpres-cli session open NAME` opens one with a name, for example for a client. It closes the automatic one.
- Only one session is open at a time, and it records the operations of every program.

## The files of a session

The [session format](session-format/README.md) defines every file and field, so that other programs can read sessions too.

| File | What it has |
|---|---|
| `sesion.toml` | Name, dates, versions, computer, bridges with their serial numbers, buses with their last settings, flags, who opened it and how much was written. What you add later in Glossa is apart, in `[notes]`. |
| `transacciones.jsonl` | Everything that happened, in order, with one JSON object in each line |
| `escrituras.log` | One line for each write, with its result. It only exists if something was written. |
| `memoria-1.bin` | A [copy of a flash memory](protocols/spi.md#copy-a-flash-memory). `transacciones.jsonl` says whether it is complete and verified. |
| `captura-1.sr` | What a [logic analyzer](protocols/logic-analyzer.md) captured. PulseView and `sigrok-cli` open it. |
| `espectro-1.csv` | The levels of a [radio spectrum](protocols/radio.md), which are relative and not calibrated. A spreadsheet opens it. |
| `sensores-radio-1.jsonl` | The messages of the [radio sensors](protocols/radio.md#sensors) that you chose. Those of others are never there. |
| `sensores-lora-1.jsonl` | What the [LoRa nodes](protocols/lora.md) that you chose measured. Those of others are never there. |
| `trafico-1.btsnoop` | The [traffic of a Bluetooth device](protocols/ble.md#record-the-traffic-of-a-device). `btmon` and Wireshark open it. **It can have personal data of whoever uses the device.** |
| `can0.log` | The frames of a [CAN](protocols/can.md) interface, in the format of `candump`. It only exists if something arrived. |

`interpres-cli session show` says what `sesion.toml` has.

| State | Meaning |
|---|---|
| `open` | Being recorded. The counters are only updated when it is closed. |
| `closed` | Complete |
| `interrupted` | The daemon stopped suddenly. Every complete record was kept, and the incomplete last lines were discarded and counted. |

| Result | Meaning |
|---|---|
| `ok` | The kernel confirmed it |
| `error` | It failed. `error` says why, and no bytes are recorded as read. |
| `unknown` | It may have happened or not: there was a timeout, a disconnection or a crash. Interpres never repeats it. |

A write has two records: `intent`, which reaches the disk **before** the bus is touched, and `operation`, with its result. Data that is missing has a `loss` record with the reason.

**A field that is missing was not recorded.** Sessions of format 1, made before December 2026, do not say with which computer, serial numbers and flags they were made. Interpres opens them, shows those fields as not recorded and never converts them. A program that finds a later format says so and leaves the session alone.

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
- `--exclude` leaves out `configuration`, `measurements`, `received`, `writes` or `records`, and can be repeated. The report says what was left out. Failures and missing data are always in it, and so are the serial ports that do not report reception errors.
- Long sessions have up to 300 rows of each kind, and the first 4,000 bytes of each serial port. The report says when there is more.
- [Loops of 4 to 20 mA](protocols/current-loop.md) are calculated again from their voltages. If the resistor was corrected, the report shows both.
- Values of known chips appear if the session has all their bytes, and their identifier or, for those that have none, which chip the user chose. They have the same notices as when they were read. Modbus registers appear as raw numbers, and only from complete answers.

Read it before you send it: it can have passwords and other data of the client.

## What is guaranteed

- **A write that cannot be recorded is not done.** With less than 1 MiB free, writes are rejected.
- Reads reach the disk every second and when the session is closed. A power cut can lose the last second of reads, but never the intent of a write.
