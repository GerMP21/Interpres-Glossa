<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Infrared

Interpres records the code of a button of a remote control and sends it again as it was measured. It does not need to know the brand.

> **It has never been tried with a real transceiver.** The only one in the [table](../bridges.md) is provisional: do not buy it because of this page. The public list of USB identifiers calls it a receiver, so it may not send. `ir show` says what a connected one can do.

It is off by default. Set `ir = true` in `/etc/interpres/flags.toml` and restart the service. The kernel needs the driver `mceusb` and its option `CONFIG_LIRC`.

## Record a button

Aim the remote control at the receiver, from a few centimetres. Then run the command and press the button **only for a moment**:

```console
$ interpres-cli ir show mceusb-0001/ir
It receives and sends.
```

```console
$ interpres-cli ir record mceusb-0001/ir tv-power.ir
34 pulses in 86.1 ms, saved in tv-power.ir
```

The file is the text that `ir-ctl` of `v4l-utils` also uses, with the microseconds of each pulse and each space. The code is also in the [session](../sessions.md). An existing file is never replaced.

## Incomplete codes

```console
$ interpres-cli ir record mceusb-0001/ir cut.ir
2 pulses in 11.8 ms, saved in cut.ir
INCOMPLETE, so it cannot be sent: it is too short to be a code; aim at the receiver and press again.
```

A code is incomplete if the receiver lost a part, the time ended before it did, it lasts more than 1 s or it has fewer than 7 pulses. **Interpres cannot see everything:** if something covered the remote control in the middle, the rest can look whole. Record the button twice and compare the files.

## Send it

```console
$ interpres-cli ir send mceusb-0001/ir tv-power.ir
Sent once. Nobody can know from here whether a device obeyed.
```

Sending is a [write](../security.md): it asks for a confirmation and is recorded before it happens, in `escrituras.log`. It drives no circuit, so it needs no voltage. It is sent once, and nothing is repeated.

**Think of what will move.** Doors, blinds, heaters and machines also use infrared, and somebody can be next to them. Send only codes of your own equipment, or with permission.

## Limits

- Some devices only receive and others only send. `ir show` says it, and Interpres refuses the rest with the reason.
- A code has at most 1023 times and 1 s, which is what the kernel takes.
- If the receiver does not measure the frequency of the light, 38 kHz is sent. Almost every remote control uses it. If yours does not, write its frequency in the file, such as `carrier 36000`.
- Air conditioners send their whole state in each button, so a recording repeats that state.
- Interpres does not name the protocol of a code, does not send continuously and has no list of brands.
