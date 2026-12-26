# Design

## Context

See `proposal.md` for the reasons. The logic analyzer (`pc-306`) already set the pattern for hardware without a kernel driver: a separate GPL program, an empty environment, a pipe, and a file that Interpres writes.

`rtl_power` and `rtl_test` from `rtl-sdr` 2.0.3 were tried on 2026-12-26 with Germán's receiver, a generic RTL2832U with an FC0013 tuner:

| Tried | Seen |
|---|---|
| `rtl_test -t` | Name of the tuner and 23 gains in 0.4 s, and it ends with 0 |
| 433 to 435 MHz, bins of up to 10 kHz | One row of 256 levels each second, with about 11 % of a core |
| 902 to 928 MHz, bins of up to 50 kHz | 13 tunings each second, and one row for each of them |
| First row of a capture | 16 to 32 samples for each bin, against more than 4000 in the next ones |
| 434.0 MHz, the center of a tuning | A constant peak in every sweep |
| 1500 MHz, over what the FC0013 reaches | Levels as if all were well, and it ends with 0 |
| `-d 7` with one receiver | It used that receiver, whose serial number starts with 7 |
| 24 to 1100 MHz, stopped with SIGTERM | No row in 12 s, and still alive 3 s after the signal |
| While `rtl_433` had the receiver | `usb_claim_interface error -6` |

Measured later, for task 1.1:

| Width | Interval asked | Time of a sweep | Until it ends after SIGTERM |
|---|---|---|---|
| 1.74 MHz | 1 s | About 1 s | Less than 0.5 s |
| 20 to 26 MHz | 1 s | About 0.85 s to 1 s | 0.26 to 0.5 s |
| 50 MHz | 2 s | About 1.5 s | 1.3 s |
| 100 MHz | 4 s | About 3.3 s | 2.94 s |

SIGKILL leaves the receiver usable. Disconnecting it during a capture was only simulated.

So its exit code and its output do not prove that a measurement makes sense. Its help calls the levels dBm, but nothing calibrates them.

## Goals / Non-Goals

**Goals:**

- Contain the failures of the receiver outside the daemon.
- Never show a level that the receiver could not measure.

**Non-Goals:**

- Decoding, audio, raw samples, transmission, direct sampling and the voltage for the antenna.
- Other receivers, such as Airspy, HackRF or those of SoapySDR.
- More than one receiver at a time.
- LoRa. An RTL-SDR can show its activity, but decoding it needs GNU Radio, and the sensors with a Heltec have their own change.

## Decisions

### `rtl_power` as a separate program

It measures, averages and hops, and the package has it. Three alternatives were rejected: linking `librtlsdr`, which our license rules do not allow; reading raw samples from `rtl_sdr` and making our own transform, which moves 2 to 5 MB/s and only gives a faster waterfall; and `rtl_433`, which decodes sensors and does not give a spectrum. The second one stays possible later behind the same interface.

It runs as in `pc-306`: fixed path, empty environment, no inherited capabilities, arguments built from closed types and numbers, and killed and waited for on every way out. The options `-T` (antenna voltage) and `-D` (direct sampling) do not exist in our code, and a test looks at the arguments.

### A second exception to the kernel only

The kernel has a driver for these receivers, but for television. ADR 0013 names this exception and repeats the limits of 0007. `CLAUDE.md`, the safety page and the page of the parts say today that the analyzer is the only one, so they change too.

### A bus of its own

The receiver is a bridge of the table with a new protocol, and its bus is `rtlsdr-<serial or port>/radio`. The interface is `eco.interpres.Radio`, with `Describe` and `Capture`, and the capture can be stopped as the others. It only receives, so it needs neither a voltage nor a confirmation, but it does need to own the bus.

### Tuner first, then the range

Before each capture, `rtl_test -t` says the tuner, and the request is checked against a table of ranges that comes from public documentation, named in `crates/SOURCES.md`. With an unknown tuner the capture is allowed and says that the range could not be checked, because rejecting it would leave out working receivers.

### Only one receiver

`-d` accepts a position or a part of a serial number, and generic receivers share their serial numbers. With only one connected, position 0 is not ambiguous. With more, the request is rejected.

### Sweeps, not rows

`rtl_power` writes one row for each tuning. The rows with the same time are joined in one sweep, which is complete only when it has every frequency of the plan. A row that does not parse, a level that is not a number or a frequency outside the plan ends the capture with an error. A sweep that is cut is discarded and counted.

### False peaks

The center of each tuning is computed from the limits of its row. The bin that contains it and the one on each side are marked. They are not deleted, since a real signal can be there: the way to know is to move the range a little and capture again.

### Limits

100 MHz of width, 4096 bins for each sweep and one hour. The interval is one second up to 28 MHz, 2 seconds for 50 MHz and 4 for 100 MHz, from the measurements above, because the help of `rtl_power` warns of errors when a sweep takes longer than its interval. A capture ends by its time, once it has two sweeps. A capture without a sweep in three intervals plus 10 seconds is ended.

### Stopping

SIGTERM, 2 seconds, and then SIGKILL, which a sweep of 100 MHz needs. The next capture checks that the receiver answers.

### Permissions

The package `rtl-sdr` has `10-rtl-sdr.rules`, which gives the receiver to the group `rtlsdr` and to the person at the computer. Our `70-interpres.rules` comes later and gives the group to `interpres`; the access of the person at the computer stays, so Gqrx continues to work. Somebody who depends only on the group `rtlsdr`, for example through SSH, loses access: the page of the receiver says so.

Only `0bda:2832` and `0bda:2838` are in the list, never the whole manufacturer: the card reader of this laptop is also `0bda`.

### The driver of television

The package blocks `dvb_usb_rtl28xxu`, but it can stay loaded until the next start. Interpres reads in sysfs who has the receiver and says it. It does not unload anything.

### `espectro-N.csv`

One line for each part of a sweep, after a line with the names of the columns: `sweep,part,parts,time,low_hz,step_hz,samples,levels_db`, where `levels_db` has the levels separated by spaces. A spreadsheet opens it, and a cut last line is recognized. The tuner, the gain, the marks and what is missing are in the operation `radio.spectrum` of `transacciones.jsonl`. The output of `rtl_power` is not kept as it is, because it says dBm and has the first sweep unmarked.

The format is still version 2, as with `trafico-N.btsnoop`: no version was released, and a reader must already ignore what it does not know.

### Live data

A new kind of stream, `spectrum`, with one sweep in each record. Losing one for a slow client does not affect the file. An old client says that it does not know the kind.

### Glossa

The chart follows `chart.rs`, and the waterfall is a texture with one row for each sweep, with 600 sweeps at most. If they do not fit, a row has the highest levels of several, and so does a column, so that a short or narrow signal does not disappear. The colors go from dark to light so that they work without distinguishing hues. The receiver has a bus, so its screen opens from **Equipment** and **Choose by protocol**, as those of the other bridges, and not from **Radios and network**, which has what belongs to the computer.

### Tests

A small program answers as `rtl_power` and `rtl_test`, with text written by us in the observed form, and also fails as they do: levels out of range, silence, a cut row, a busy receiver and no reaction to SIGTERM. The recorded sweeps of the real receiver are not published, because they say something about where they were made.

## Risks / Trade-offs

- [The output of `rtl_power` is not a stable interface] → Parse strictly and stop on anything else. The programs do not say their version, so the session has their name and SHA-256.
- [A short transmission falls between two tunings] → Say it in every result, and recommend the narrowest range.
- [Overload by a strong transmitter creates false signals] → Explain how to check: lower the gain and see whether they fall together.
- [The range in the table is typical and not a promise] → Say "typical range" and name its source.
- [`rtl_power` may be missing in another distribution] → Optional dependency, with an error that says what to install.
- [Listening to others] → Only levels are kept, never content. The manual says that rules about receiving differ in each country.
- [More work before the bench] → It is outside the MVP and nothing waits for it.

## Migration Plan

The flag is off, so nothing changes for who does not use it. Going back is turning it off or removing `rtl-sdr`; the recorded files stay readable.
