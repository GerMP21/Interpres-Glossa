# Design

## Context

See `proposal.md` for the reasons. `logic.rs` finds the analyzer by its USB address, runs `sigrok-cli` with `fx2lafw`, asks it for channels and rates, and counts the samples that come through a pipe.

The one of the Pico is a serial port, interface 9, that speaks the protocol of the driver `ols`. Facts of its `INTEGRATION.md` at `a287892`, seen there with `sigrok-cli` 0.7.2 and an emulator:

- `--show` announces rates up to 200 MHz and compression, because the driver says the same for every analyzer. The board does not answer to them and `sigrok-cli` waits forever. It also does it if the board lost samples.
- Rates of 100 MHz divided by an integer. The driver rounds the others almost in silence.
- 221,760 samples with channels 0 to 7 or 8 to 15, and 110,880 with both groups.
- Triggers by level, all at once: up to 20 MHz with one group and 10 MHz with both.
- Nothing arrives until the capture ends.

## Goals / Non-Goals

**Goals:**

- The same path for both analyzers after the first sample.
- No capture can wait forever.

**Non-Goals:**

- Speaking the protocol of the analyzer ourselves. It would avoid the lack of errors, but the format and its driver already exist, and a third analyzer would need a third implementation.
- Showing the trigger in the waveform. What sigrok gives does not say the exact sample.

## Decisions

### The analyzer is a kind, by bridge

The table says which one: `Fx2`, or `Ols` with its interface, clock, memory and trigger rates. For `Ols` the description comes from the table and not from `--show`, which is wrong. `--version` is still checked.

The node is the serial port of that interface, checked like any other one, and `Protocol::Logic` stops meaning "the whole USB device" always. The argument is `ols:conn=/dev/` and the name of the node, which no user writes. The identifier is `<bridge>/logic`, and does not use the flag `logic_analyzer` alone: `pico` must be on too.

This keeps ADR 0007: this analyzer goes through a driver of the kernel, `cdc_acm`, so it needs no direct access to USB, and sigrok stays in another process.

### Limits before starting

The rate must divide the clock exactly. The samples are compared with the memory of the groups that the channels use, and the rate with the one of triggers. Everything that the board would answer with silence is refused before.

### Triggers

The request gets the levels of the channels, the percentage from before (0 by default) and the seconds of waiting (30 by default, one hour at most). They become `--triggers 4=0,5=1` and `captureratio`. The session records what was asked. The condition is a level: the texts say it, because everybody expects an edge.

### Limits of time

The duration of the capture plus 5 seconds, and the wait if there is a trigger. At the end, the process is stopped as today. Without samples the result is an error of its own, "nothing arrived", with both possible reasons. There is no way to know which one it was, so neither is chosen.

After stopping it, the board can still be capturing. The next use starts with the reset of the protocol, which `ols` sends when it opens the port; the test does two captures in a row after a stopped one.

Progress: while nothing arrives, the clients show the time and not a percentage of 0.

### What the driver was seen to do

It sends four bytes for each sample, also with 16 channels, so the two that no channel uses are left out. It asks for groups of four samples, and with another number it leaves out the first ones, not the last ones. So the daemon asks for more and cuts the end.

### Scripts

Captures are not in scripts, neither the ones of the FX2 nor these: a script repeats what the buses answered, and a capture is a file. `logic capture` can be called from the shell.

### How it is tested

A fake `sigrok-cli`, as today, that also hangs, gives fewer samples and ends well with none. In the VM, the emulator of `pc-515` gives a known counter in its pins, so every sample can be compared.

## Risks / Trade-offs

- [A board that fails looks like a trigger that never came] → Both reasons are in the message, and a capture without a trigger tells them apart.
- [`ols` and the board could disagree in a newer version] → Only versions 0.7 are accepted, as today.
- [Inputs of 3.3 V, while the FX2 accepts 5 V] → The voltage of the bridge refuses 5 V, unlike with the FX2, and the form says it.

## Migration Plan

Requests without trigger work as before. Old sessions do not change.
