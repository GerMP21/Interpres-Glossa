<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# CAN

**Interpres only listens to CAN.** It cannot send a frame, and it uses the adapter in listen-only mode, in which the controller does not even acknowledge what it receives. The other modules do not notice it.

## Before connecting to machinery

Read [Safety with machinery](../safety.md) first. You need the written authorization of the owner, even if you only listen.

> **On equipment with 12 V or 24 V, use only an adapter with galvanic isolation.** Without it, a difference between grounds can destroy the adapter, the computer and the modules of the machine.

- Look for "isolated" in the manufacturer's specifications, with its voltage. No model has been tested by this project yet, so there is no list of accepted adapters. Interpres cannot detect whether yours is isolated.
- Connect CAN H, CAN L and the ground of the adapter's bus side.
- **Leave the 120 Ω termination of the adapter disconnected.** A machine already has one at each end of its bus, and a third one alters the signal.
- Use a diagnostic connector. Do not cut or pierce cables.

## Enable it

CAN is off in a new installation. Set `can_listen = true` in `/etc/interpres/flags.toml` and restart the service.

## Listen

```console
$ interpres-cli can monitor candlelight-0001/can0 --bitrate 250000 --seconds 1
    0.000000  18FEF100  [8]  FF FF FF 00 00 00 FF FF
    0.099871  0CF00400  [8]  F0 7D 87 68 13 00 F0 87
```

- `--id 123` shows only one identifier, and can be repeated. Write 3 digits for a standard identifier and 8 for an extended one: `123` and `00000123` are different. `--id 18FE0000/1FFF0000` compares only the bits of the second number.
- **What a filter hides is recorded anyway.**
- You must know the speed. J1939 uses 250 or 500 kbit/s; ISOBUS uses 250 kbit/s. With a wrong one only errors arrive, but the bus is not disturbed.
- CAN FD is not supported. Its frames appear as errors.

## Activity of each identifier

```console
$ interpres-cli can stats candlelight-0001/can0 --bitrate 250000 --seconds 10
      ID    Frames  Period ms    Last s  Data
0CF00400       100      100.0       0.1  F0 7D 87 68 13 00 F0 87
18FEF100        12      100.1       8.8  FF FF FF 00 00 00 FF FF
112 frames, 0 lost, 0 errors
```

`Last s` is the time since the last frame. An identifier stays in the list when it stops appearing, which is how you see that a module went silent. The list has room for all the standard identifiers and 4096 extended ones; it says how many frames did not fit.

## The two barriers

1. **The controller.** Before using an adapter, Interpres asks the kernel whether it has a listen-only mode, enables it, and asks again whether it is active, before and after connecting to the bus. If any answer is not clear, the adapter is not used. It checks again twice per second, and disconnects from the bus if another program changed the mode.
2. **The program.** Interpres has no code to send a frame, and its [API](../api.md) has no method for it.

An adapter could announce the mode and not respect it. Only a measurement with another analyzer can tell, which is part of the acceptance of each model.

**Close other programs that use the same adapter.** Interpres cannot protect the bus from a program with administrator rights.

## The recording

The [session](../sessions.md) stores every frame in `can0.log`, with the name of the interface, in the format of `candump`:

```text
(1766492994.123456) can0 18FEF100#FFFFFF000000FFFF
```

You can open it with [can-utils](https://github.com/linux-can/can-utils), SavvyCAN or python-can:

```bash
log2asc -I can0.log can0       # converts it for other programs
canplayer -I can0.log vcan0=can0   # replays it on a VIRTUAL interface
```

**Never replay a recording on a real bus:** that sends every frame to the machine.

The format has no place for what was lost nor for the origin of the time, so both are in `transacciones.jsonl`:

- `time_source` is `adapter` if the adapter has its own clock, and `system` otherwise. The first is much better for intervals of milliseconds. The date always comes from the computer.
- `loss` lines say how many frames the kernel discarded.
- Identifiers that start with `2` and have 8 digits are reports of errors from the adapter, not traffic.
