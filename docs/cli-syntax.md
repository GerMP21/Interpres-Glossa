<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Interactive mode

```bash
interpres-cli interactive mcp2221-0001/i2c
```

The bus is optional: `use BUS` takes one later. `help` lists the commands of the current bus, Tab completes them and the arrows repeat earlier lines.

```console
mcp2221-0001/i2c> [0x76 0xd0 r:1]
60
mcp2221-0001/i2c> voltage 3.3
mcp2221-0001/i2c> [0x76 0xf4 0x27]
Wrote 2 bytes to 0x76.
mcp2221-0001/i2c> [0x76 0xf4 r:1]
27
mcp2221-0001/i2c> use mcp2221-0001/gpio
mcp2221-0001/gpio> get 0
Line 0 is low.
mcp2221-0001/gpio> quit
```

## Transfers

The syntax is inspired by the one of the Bus Pirate, but it is not the same.

| Element | Meaning |
|---|---|
| `[` | Start |
| First number | Address of the device, with 7 bits |
| Other numbers | Bytes to write: `31`, `0x1f` or `0b11111` |
| `reg16:N` | Number of a 16-bit register, only to read it |
| `r:N` | Read N bytes. `r` reads one. |
| `]` | Stop |

| Example | Meaning |
|---|---|
| `[0x50 0x00 r:8]` | Read 8 bytes from register 0x00 |
| `[0x50 reg16:0x0010 r:8]` | Read 8 bytes from the 16-bit register 0x0010 |
| `[0x50 r]` | Read one byte from wherever the device is |
| `[0x76 0xf4 0x27]` | Write 0x27 to register 0xf4 |

A line is checked completely before anything is sent:

| Line | Error |
|---|---|
| `[0x50 0x00` | `]` is missing (column 11) |
| `[0xA0 r:1]` | `0xA0` is not a 7-bit address, which goes up to 0x7f. If it is an 8-bit address, its 7-bit equivalent is 0x50 (column 2) |
| `[0x50 r:1 0x00]` | Nothing can follow a read except `]` (column 11) |

**Interpres never converts an 8-bit address,** because it could reach another device.

## Reads and writes

**Only a read, or one byte followed by a read, counts as a read.** Everything else is a write, so it needs `voltage` and a [confirmation](security.md).

That includes `[0x76 0xf4 0x27 r:1]`: a chip with 8-bit registers would store the second byte. For a memory with 16-bit addresses, `reg16:` says that they are the number of a register, so it reads without a confirmation.

Writes at 0x50-0x57, where most memories are, need the word `memory` before them: `memory [0x50 0x00 0xff]`.

## Known chips

`chip 0x40 ina219 shunt=0.1` shows the values of a [known chip](chip-profiles.md) with their units. It has the address, the name of the chip and its settings. If the chip has to be told to measure, that is a write, and it needs `voltage` before.

## SPI

SPI has no addresses, so all the numbers are bytes to send. There is no `reg16:`, and [every transfer is a write](protocols/spi.md#authorization).

| Line | Meaning |
|---|---|
| `[0x9f r:3]` | Select the chip, send 0x9f, read 3 bytes and release it |
| `[0x05 0xff]` | Send two bytes and show the two that arrive meanwhile |
| `checked [0x9f r:3]` | The same, once you [measured the signals](protocols/spi.md#ch341a) of a CH341A |

`r:N` sends 0xff while it reads, and only shows those N bytes. It uses mode 0 and the bridge's own clock. For others, use [`spi transfer`](protocols/spi.md).

## Outputs

A line that `set` makes an output returns to input with `release`, when you take another bus and when you leave.

## Without a terminal

To repeat operations, a [script](scripts.md) is safer than a pipe: it is checked first and stops when something fails.

Lines can also come from a pipe. **A line that fails does not stop the next ones.** The exit code is that of the first failure.
