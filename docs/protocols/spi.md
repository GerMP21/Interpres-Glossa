<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# SPI

The [CH341A](#ch341a) offers SPI and, as experimental ones, the [CH347T](../bridges.md#ch347) and the [Raspberry Pi Pico](../pico.md). **None has been tested with real hardware yet.** The examples use the simulated bridge of the tests.

## Wiring

1. **Measure the voltage first.** Many flash memories take 3.3 V and some only 1.8 V. A signal of 5 V can destroy them. Interpres only works with circuits of 3.3 V and 5 V.
2. With the circuit off, connect GND to GND.
3. Connect the signals:

   | Bridge | Chip | Other names in the chip |
   |---|---|---|
   | CS | CS | CE, SS, NSS |
   | CLK | CLK | SCK, SCLK |
   | MOSI | DI | SDI, SI, IO0 |
   | MISO | DO | SDO, SO, IO1 |

4. In a flash memory, WP and HOLD must be high.
5. Power the chip from only one supply.

If the chip is soldered on a board, its processor may use the same lines. Keep it in reset or off, or both will talk at the same time.

## Transfer

SPI sends and receives at the same time: for each byte that goes out, one comes in. CS stays active during the whole transfer.

```console
$ interpres-cli spi transfer simulated-0001/spi 0x9f --read 3 --voltage 3.3
ef 40 18
4 bytes transferred. SPI does not tell whether a chip answered.
```

- `--read N` sends N more bytes, 0xff, and only shows what arrives with them. Without it, everything that arrives is shown.
- `--mode` goes from 0 to 3. The datasheet says which ones the chip accepts. 0 is the usual one.
- `--clock` is the highest clock in Hz. The answer separates the one that was requested and the one that the driver accepted. **The real one is `unmeasured`.**
- `--cs-high` is for the few chips that are selected with a high level.
- A bridge with several chip selects has one bus for each: `/spi` is the first one and `/spi-cs1` the next.
- After a transfer without an answer, a [Pico](../pico.md) sends nothing more by SPI until it is connected again, because the answer could arrive later.
- What the [bridge cannot do](../bridges.md) is rejected before CS is activated. A transfer that is too long is never split, because the chip would take the second part as another command.

## Copy a flash memory

`flash` only sends commands that read: identity, parameters, status and content. **It has no way to erase or program.** It has not been tested on the bench yet.

1. **Find the supply voltage in the datasheet.** Many memories of 8 pins take 3.3 V, and the ones of 1.8 V look the same. Interpres does not support 1.8 V.
2. Power the board off, and disconnect its supply and its battery.
3. Put the clip with its pin 1, usually the red wire, on the pin 1 of the memory, which has a dot. Clean the pins first.
4. **The bridge powers the memory, and through it the rest of the board.** If the board takes too much current, the voltage falls and the copy is wrong. Then disconnect the supply of the clip, power the board with its own supply, keep GND joined, and hold its processor in reset.
5. Identify the memory:

   ```console
   $ interpres-cli flash identify simulated-0001/spi --voltage 3.3
   JEDEC ID      ef 40 10
   Manufacturer  Winbond
   Memory        not known
   Capacity      65536 bytes, the memory says it
   ```

   Compare it with what is printed on the chip. If no response is observed, check the clip, its orientation and the supply.
6. Copy it with `interpres-cli flash dump BUS --voltage 3.3`. Ctrl+C stops it.

The copy is `memoria-N.bin` in the [session](../sessions.md), with its SHA-256. Close the session and export it to take it out. `interpres-cli` ends with 5 if the copy is partial or unreliable.

| Result | Meaning |
|---|---|
| Verified | Two readings were identical. It is what to give to a client. |
| Not verified | It was read once, because of `--once` or because the second reading did not end |
| **Unreliable** | The second reading was different. The address of the first difference is shown. Improve the contact, or stop the processor of the board. |
| **Partial** | It ended early. The file only has the bytes that are valid. |

- Every 64 KB the memory must identify itself again, or those bytes are not stored: a clip that moved reads the same as an empty memory.
- Two identical readings do not prove that they are right. A line that is always wrong, or a clock that is always too fast, gives the same mistake twice. Read it again with a lower `--clock`, if the bridge can change it, and look for something known in the file.
- The capacity comes from the memory (SFDP), or else from a datasheet that Interpres knows. If neither gives it, use `--capacity` with the one of the datasheet.
- A memory of more than 16 MB is read with a command that has addresses of 4 bytes and does not change its mode. If it is not known whether the memory has it, nothing is copied.
- If the memory is erasing or programming, something else uses it, and nothing is copied.

## CH341A

These are the cheap programmers with a socket for 8-pin memories. **Many of them drive CS, CLK and MOSI at 5 V, even with the supply at 3.3 V**, which can destroy a 3.3 V memory.

1. Set the jumper for programming, not for the serial port. It must appear in `interpres-cli bridges` as `ch341a`.
2. **Without a chip**, measure the supply, CS, CLK and MOSI against GND with a multimeter. CLK and MOSI may stay low until a transfer.
3. If something exceeds what the chip accepts, do not connect it.
4. Add `--signals-checked` to each command, or `checked` before a line of the interactive mode or a script. Interpres sends nothing without it.

It only has mode 0 and one chip select, and its clock cannot be changed. The [limits](../bridges.md#spi-limits) come from the kernel driver.

## An answer proves nothing

In SPI nobody confirms anything. The kernel says that all went well also without a chip. If only `ff` or only `00` arrives, there may be no chip, no power or a wrong wire. To know that a chip is there, ask for something that you can recognize, such as its identifier.

## Authorization

**Every transfer is a write.** Interpres cannot know what a byte means for the chip: `0x06 0xc7` are only two numbers, and in many memories they are the commands that allow writing and erase everything. So each transfer needs `--voltage` and a [confirmation](../security.md), and it is recorded in [`escrituras.log`](../sessions.md#the-files-of-a-session) before it is sent.

A [copy](#copy-a-flash-memory) only reads, but it sends signals to the circuit. It needs `--voltage` and the confirmation of the session, and it is one record.

## Check the bridge

Join MOSI to MISO, without a chip, and send different bytes. The same ones must arrive:

```console
$ interpres-cli spi transfer simulated-0001/spi 0x00 0x01 0x55 0xaa 0xfe --voltage 3.3
00 01 55 aa fe
5 bytes transferred. SPI does not tell whether a chip answered.
```

This does not check the order of the bits, CS or the mode, since a mistake there goes and comes back. Only a known chip does.
