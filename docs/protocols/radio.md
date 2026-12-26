<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Radio spectrum

An RTL-SDR receiver measures how strong the radio is at each frequency of a range. It answers questions such as whether a remote control transmits, at which frequency, or whether something interferes with a sensor.

**It only receives.** Nothing here can transmit, and it does not decode what others send: only levels are kept.

It was tried with one receiver, a generic one with the tuner FC0013. The examples use the simulated receiver of the tests.

## The exception

The kernel has a driver for these receivers, but only for television. The programs `rtl_test` and `rtl_power` of the package `rtl-sdr` use the USB device directly (`docs/adr/0013` in the repository says why). They run in another process, without the network capability of the daemon, and stop when the capture does.

## What you need

1. A receiver with the USB identifier `0bda:2832` or `0bda:2838`, which almost every RTL-SDR has. Only one can be connected.
2. The package `rtl-sdr`, with the package manager of your distribution.
3. An antenna for the frequencies that you look for. Its length matters more than the receiver.
4. The flag, in `/etc/interpres/flags.toml`. Restart the service after that.

   ```toml
   radio_spectrum = true
   ```

**Never connect the receiver to the output of a transmitter**, such as a handheld radio. That destroys the receiver.

## Measure

1. See what the receiver has:

   ```console
   $ interpres-cli radio show rtlsdr-00000001/radio
   Tuner    Fitipower FC0013
   Reaches  22 MHz to 1100 MHz, usually
   Gains    -9.9, 0.0, 7.1, 19.7 dB
   Program  rtl_power
   ```

2. Measure a range, and use the remote control meanwhile:

   ```console
   $ interpres-cli radio spectrum rtlsdr-00000001/radio --from 432.5M --to 434.5M --time 10s
   432.5 MHz to 434.5 MHz with the tuner Fitipower FC0013, gain 19.7 dB.
   10 sweeps.

   Frequency        Highest level
   433.917969 MHz     10.2 dB
   433.5 MHz          -5.0 dB  (?)
   Usual level       -19.6 dB
   ...
   ```

   Ctrl+C stops it, and what was measured stays.

The levels are in `espectro-1.csv`, in the [session](../sessions.md). A spreadsheet opens it, and the [format](../session-format/README.md#spectrum) is published.

| Option | Without it |
|---|---|
| `--step 10k`: detail | The range in 400 parts. The receiver can give up to twice the detail. |
| `--gain 19.7`: one of the gains of `radio show`, or `auto` | The highest one |
| `--time 5m`: up to one hour | 10 seconds |

| Limit | Value |
|---|---|
| Width of a range | From 100 kHz to 100 MHz |
| Detail | From 500 Hz to 100 kHz, in up to 4096 parts |
| Time of a sweep | 1 second up to 28 MHz, 2 seconds for 50 MHz and 4 for 100 MHz |

## What the levels say

- **They are relative decibels, and nothing calibrated them.** They are not dBm, although other programs write that. A level only says that something is stronger than another thing.
- Only compare captures with the same receiver, antenna, place and gain. With `auto`, the receiver changes the gain by itself, so nothing can be compared.
- What stands out is 6 dB or more over the usual level, which is the median of the range.
- **"No signal was observed" does not mean that nothing transmits.** The receiver measures about 2 MHz at once and goes through a wide range in pieces. A signal shorter than a sweep can fall in the wrong moment. To look for a short one, use the narrowest range.
- The first sweep is in the file, but it does not count: the receiver is still settling.

## False signals

- **`(?)` marks what the receiver itself can have produced.** It gives a constant peak at the center of each piece that it measures. Measure again with a range that starts a little higher: the false one moves, and a real signal stays at its frequency.
- A strong transmitter nearby makes the receiver invent others. Lower the gain: the false ones disappear or fall much more than the real one.
- A tuner gives levels even where it does not reach, and they mean nothing. So Interpres rejects a range out of the usual one of the tuner. If it does not know the tuner, it says so and measures.

## The voltage of the antenna

Some receivers can send 4.5 V to an antenna with an amplifier, which can damage another antenna or an instrument. Interpres never turns it on, and has no option for it. If another program did, disconnect the receiver before you use it here.

## Problems

| What it says | What to do |
|---|---|
| Another program is using the receiver | Close it. `rtl_433`, `rtl_tcp` and Gqrx keep it while they run, also in the background. Interpres never closes other programs. |
| The driver `dvb_usb_rtl28xxu` of the kernel has the receiver | The package `rtl-sdr` blocks that driver from the next start of the computer on. Interpres never unloads a driver. |
| There are 2 receivers | Leave only one. Many share their serial number, so nothing tells them apart. |
| The receiver stopped answering well | Connect it directly to the computer, without a hub or a long extension. |
| It is INCOMPLETE | The reason is there. Every sweep of the file is whole. |

The rules of Interpres give the receiver to its own group. Whoever is at the computer can still use it with other programs. **Who used it only because of the group `rtlsdr`, for example through SSH, cannot any more.**

What can be received, and what can be done with it, depends on the laws of each country.
