# Design

## Context

See `proposal.md` for the reasons. Since Linux 6.17 a PWM chip whose driver has waveforms gets a node `/dev/pwmchipN`, with the requests of `linux/pwm.h`. The module `pico-io` has them since the commit `a287892` of 2026-12-28. Seen by its tests, with the emulator:

- Closing the node, or killing the program, frees its channels and leaves the pin as an input with a pull-down.
- `PWM_IOCTL_ROUNDWF` says what the board can do without doing it.
- A period of 0 stops the signal but keeps the pin as an output, **which can stay high** after a pulse at the end of the period.
- Channels 0 (GP2) and 1 (GP3) share their period, and give `EBUSY`. Channel 2 is GP10.
- From 20 ns to 167,114,250 ns. Outside, `EINVAL`.
- When the computer sleeps, Linux only turns off the channels of `/sys`. The ones of the node go on.

## Goals / Non-Goals

**Goals:**

- No signal without somebody responsible, also if the daemon dies.

**Non-Goals:**

- The files of `/sys/class/pwm`. There the signal goes on after the program ends, and the daemon cannot write them.
- Pulses at the end of the period, and any offset.
- Turning signals off when the computer goes to sleep. It would need to delay the sleep through logind, and to do the same with GPIO outputs. It can be its own change.

## Decisions

### The node decides whether it is offered

Without a node there is no PWM, and no version is compared: one check covers old kernels and old modules. The limits of the bridge say why, because the board does have it. The udev rules give `pwmchip*` of the board to the group, and the discovery only lists chips with a node.

### Stopping is releasing

`PWM_IOCTL_FREE`, never a period of 0. The daemon keeps the node open while any channel of a client is on, and closes it with the bus. This is the same life as the outputs of `pc-012`, with one advantage: if the daemon is killed, the kernel does it.

### The order of an operation

1. Check what does not need the bridge: channel, range, and pulse not longer than the period.
2. Request the channel. Its pin stops being GPIO and does not change.
3. Ask for the real values, and return them to the client, which shows them.
4. With the permission and the previous record, set the waveform, rounded.
5. Read it back and compare it with step 3. A difference is an error.

Two methods do it: `Round`, which needs no permission and frees the channel if it was not in use, and `Set`. The exact request (`SETEXACTWF`) was rejected: almost no useful period is exact, and the user has already seen the real one.

A failed `Set` is not repeated. If it timed out, the result is unknown and the channel is released, because leaving a doubtful output is worse than stopping it. The session records both things.

### Channels that share their period

The table says which ones, so the error can name the other channel. `EBUSY` without that explanation means that GPIO or another program has the pin.

### Units

The API uses nanoseconds, as the kernel. The commands accept `--period 20ms --pulse 1.5ms`, or `--frequency 50 --duty 7.5`, and always show both forms. The report says "requested" and "announced by the driver", never measured.

### Requests to the kernel

With `rustix`, as in `infrared.rs` and `uart.rs`, from the definitions of `linux/pwm.h`. The structure has a field that must be zero.

### How it is tested

A fake chip for units and containers. In the VM, the emulator writes each change of its pins, so the test sees what the board was told, also after killing the client and the daemon.

### When the service or the board leave

The command that holds a signal or a GPIO output follows the bridges meanwhile, and ends with an error if its bridge or the service leave. The VM showed that it went on as if the signal were there.

polkit asks once in each session, before the values of a later signal are known. So the confirmation of the client is the one that has the real values and the warning, for every signal.

## Risks / Trade-offs

- [It moves a motor or a servo by surprise] → Permission, voltage, real values, a notice on every page and the end with its client. Machinery stays listen-only: the pages say that this is for the bench and not for a machine.
- [It goes on while the computer sleeps] → The warning is in each confirmation and in `docs/safety.md`.
- [A pin gives 3.3 V and a few milliamperes] → The page says that a motor needs a driver, and a servo its own supply with GND joined.
- [Linux 6.18 LTS works and older LTS kernels do not] → Not offered there, with the reason. The phone will depend on its kernel.

## Migration Plan

An addition to the API and to the published format. Without the board nothing changes.
