<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Logic analyzer

A logic analyzer records when each line of a circuit is high or low. It answers questions that a bridge cannot: whether a clock arrives, who answers late, which line is stuck.

**It has not been tested with real hardware yet.** The examples use the simulated analyzer of the tests.

## The exception

Interpres uses its hardware through drivers of the kernel, except this and the [radio receiver](radio.md). The kernel has no driver for these analyzers, so [sigrok](https://sigrok.org) uses their USB device directly (`docs/adr/0007` in the repository says why). It runs in another process, `sigrok-cli`, without the network capability of the daemon, and it stops when the capture does.

- The daemon only has permission for the USB identifiers of the [table of bridges](../bridges.md).
- To turn it off, write `logic_analyzer = false` in `/etc/interpres/flags.toml` and restart the service.

## What you need

1. An analyzer of 8 or 16 channels with an FX2 chip. Many clones have it, sold as "24 MHz 8CH". Or a [Raspberry Pi Pico](#with-a-raspberry-pi-pico) with its firmware.
2. `sigrok-cli` 0.7. An FX2 also needs the firmware `sigrok-firmware-fx2lafw`, with the package manager of your distribution.

An FX2 has no firmware of its own: sigrok gives it one each time that it is connected, and then its USB identifier changes. Interpres keeps the same name for it. One with an empty memory, `04b4:8613`, is not recognized, because many other boards have that identifier.

## Capture

1. **Measure the voltage first.** The inputs of an FX2 are for circuits of 3.3 V or 5 V, and those of a Pico only for 3.3 V. More than that destroys the analyzer, and maybe the computer. RS-232, RS-485 and a CAN bus are not for its inputs.
2. With the circuit off, connect GND to GND, and each channel to a signal.
3. See what the analyzer has:

   ```console
   $ interpres-cli logic show fx2-usb1-3/logic
   Analyzer  simulated analyzer
   Channels  D0, D1, D2, D3, D4, D5, D6, D7
   Rates     20 kHz, 1 MHz, 24 MHz
   Triggers  none
   Program   sigrok-cli 0.7.2
   ```

4. Choose a rate of at least four times the clock of the signal, and ten times is better: 1 MHz for I2C at 100 kHz. A higher one makes a larger file and fails more on a busy USB port.
5. Capture:

   ```console
   $ interpres-cli logic capture fx2-usb1-3/logic --voltage 3.3 --rate 1M --channels D0,D1 --time 2s
   2000000 samples of D0, D1 at 1 MS per second.
   File     captura-1.sr of the session ...
   ```

   Ctrl+C stops it, and what arrived stays.

The capture is in the [session](../sessions.md). Close the session and export it to take it out. PulseView opens the file.

| Limit | Value |
|---|---|
| Channels in the file | All of them, although only the chosen ones have a name |
| Longest capture | 2,147,483,648 samples with 8 channels, and half with 16 |
| Triggers | None with an FX2: the capture starts at once |
| Analog channels | None |

## With a Raspberry Pi Pico

The [board](../pico.md) has an analyzer of 16 channels, `0` to `15`, which are its pins GP0 to GP15. It works while its other buses do, so it can show its own I2C: SDA is `4` and SCL is `5`. It is off until you turn on the board, and nobody has tried it with a real one.

```bash
interpres-cli logic capture pico-e660/logic --voltage 3.3 --rate 10M --samples 100000 --channels 4,5
```

- **Only 3.3 V.** 5 V destroys the board, unlike an FX2.
- It captures to its own memory: 221,760 samples with the channels 0 to 7 or 8 to 15, and 110,880 with both groups. They arrive at the end, so meanwhile it shows the time and not a percentage.
- From 50 Hz to 100 MHz, only the rates that divide 100 MHz exactly. For another one, Interpres says the closest.

### Wait for some levels

A trigger starts the capture when all the chosen channels have the chosen levels at once. This waits for the start of an I2C message, with 10% of the capture from before:

```bash
interpres-cli logic capture pico-e660/logic --voltage 3.3 --rate 1M --samples 10000 --channels 4,5 --trigger 4=low,5=high --before 10 --wait 60
```

- **It is a level, not an edge.** If the levels are already there, the capture starts at once.
- The channels of the trigger must also be captured.
- It works up to 20 MHz with one group of channels, and 10 MHz with both.
- It waits 30 seconds, or what `--wait` says, up to one hour.

**If nothing arrives, there is no way to know why.** The board says the same, nothing, when the levels did not happen and when it lost samples. Capture without a trigger: if that works, the levels did not happen.

## Incomplete captures

An FX2 has almost no memory, so the computer must read it all the time. If it does not, the analyzer stops. Then the result says `INCOMPLETE` and how many samples are missing at the end, and `interpres-cli` ends with 5. **The samples in the file are the ones that arrived, without gaps:** nothing is added.

To avoid it, use a lower rate, connect the analyzer to a port of the computer instead of a hub, and close what uses a lot of USB.

## Decode

`logic decode` finds the messages of I2C, SPI and UART in a `.sr` file. It needs neither the analyzer, nor sigrok, nor the daemon, and it does not change the file. For a capture that is still in a session, add `--session` with its name before the protocol.

The files of these examples are in the repository.

**I2C.** Each line is a message. The second one is for an address where there is nothing:

```console
$ interpres-cli logic decode tests/data/captures/i2c.sr i2c --scl SCL --sda SDA
0.0000350 s  start, 0x76 write, ack, 0xd0, ack, restart, 0x76 read, ack, 0x60, nack, stop
0.0004975 s  start, 0x42 write, nack NO ANSWER, stop
Problems:
  samples 1175 to 1184: nack NO ANSWER
15 results in 1225 samples at 2 MHz.
```

**SPI.** Without `--cs`, all the edges of the clock count, so a capture that starts in the middle of a byte moves all the others:

```console
$ interpres-cli logic decode tests/data/captures/spi.sr spi --clock CLK --mosi MOSI --miso MISO --cs CS
0.0000065 s  MOSI 0x9f  MISO 0xff
0.0000145 s  MOSI 0x00  MISO 0xef
0.0000225 s  MOSI 0x00  MISO 0x40
0.0000305 s  MOSI 0x00  MISO 0x18
4 results in 400 samples at 10 MHz.
```

**UART.** It decodes one line. Use the command twice for RX and TX:

```console
$ interpres-cli logic decode tests/data/captures/uart.sr uart --line TX --baud 9600
0.002083 s  0x62 b
0.003125 s  0x6f o
0.004167 s  0x6f o
0.005208 s  0x74 t
0.006250 s  0x20
0.007292 s  0x6f o
0.008333 s  0x6b k
0.009375 s  0x0d
0.010417 s  0x0a
9 results in 11500 samples at 960 kHz.
```

Each result has its first and its last sample. `--json` gives them all, with the settings, the version of the decoder and the SHA-256 of the capture, to repeat it later.

| It says | Meaning |
|---|---|
| `NO ANSWER` | Nobody acknowledged an address or a byte. In a read, the last byte always has a `nack`, and that is not a problem. |
| `INCOMPLETE` | The capture starts or ends in the middle of it, so it has no value |
| `doubtful` | The capture may have started in the middle of a message, so it may be something else |
| `WRONG PARITY`, `NO STOP BIT` | Usually the speed or the settings are not those of the device |
| `NOT RELIABLE` | There are fewer than 4 samples in a cycle of the clock, or in a bit of UART |

### Which rate to choose

| Signal | At least | Better |
|---|---|---|
| I2C at 100 kHz | 400 kHz | 1 MHz |
| I2C at 400 kHz | 1.6 MHz | 4 MHz |
| SPI at 1 MHz | 4 MHz | 12 MHz |
| UART at 115200 baud | 500 kHz | 2 MHz |

Use one that `logic show` has. If the result says `NOT RELIABLE`, capture it again: a lost edge cannot be recovered.

## Accuracy

The analyzer measures the time with its own clock, and its accuracy is `unmeasured`. An edge can be up to one sample away from its place: 1 µs at 1 MHz.
