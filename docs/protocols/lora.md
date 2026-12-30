<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# LoRa

Interpres reads what the sensors of a [Meshtastic](https://meshtastic.org) mesh measure, such as the temperature of a greenhouse some kilometers away. **It hears only Meshtastic nodes**, and not LoRaWAN nor other LoRa devices. A board with that firmware receives them, and is connected to this computer through its USB.

**It was never tried with a real board.** The tests use a simulated one, and the examples of this page come from it. [What was tested](../guide/what-was-tested.md) says it for each device.

## Your board can transmit

**Interpres never asks the board to transmit, and cannot prevent it.** A Meshtastic board is a member of its mesh: with its usual settings it announces itself, sends its own telemetry and repeats the messages of others, also while nobody uses it. Interpres says at the start what the settings of the board say about it, and changes none of them.

- **Never turn a board on without its antenna.** Transmitting without it can damage the radio.
- **Choose the region of your country**, with the application of Meshtastic. It decides the frequencies and the power, and the wrong one can be illegal. Without a region, the board does not transmit. Uruguay is not in its list, and Interpres suggests none: ask URSEC which one is allowed.
- To make it transmit less, use the role `CLIENT_MUTE`, which does not repeat the messages of others, or turn off its transmission in its LoRa settings.

Two things are **not known yet**, because they need a real board: whether one with its transmission off still receives, and whether opening its port restarts it.

## What you need

1. A board with the Meshtastic firmware, its antenna and a USB cable that carries data. It is expected to work with the Heltec WiFi LoRa 32 V3, whose CP2102 is a [serial port](uart.md) that Interpres knows. Install the firmware with the [official tools](https://flasher.meshtastic.org); Interpres does not install it.
2. At least one more node with a sensor, in the same channel and with the same settings of the radio.
3. The package `interpres-lora-reader`. It is another program, under the GPL, that only reads the board.
4. The flag, in `/etc/interpres/flags.toml`. Restart the service after that.

   ```toml
   lora_sensors = true
   ```

## Look at the board

```console
$ interpres-cli lora show cp210x-usb1-4/uart0
Node          !11111111
Firmware      2.7.15
Role          CLIENT_MUTE
Region        ANZ
Radio         LONG_FAST, slot 20
Transmission  on: it transmits by itself, as part of its mesh

Never let it transmit without its antenna, which damages the radio.
```

**Choose the port of the board.** `interpres-cli bridges` lists the ports. To know what is there, Interpres sends a few bytes that ask for the state. Another device in that port would get them too, and nobody knows what it would do with them. If nothing answers as a Meshtastic board in 20 seconds, the port is released and nothing is tried again.

## Receive

```console
$ interpres-cli lora sensors cp210x-usb1-4/uart0 --time 2h --save a1b2c3d4
10:00:03  Roof (!a1b2c3d4)          temperature 21.5 °C, humidity 40 %  (-97 dBm)  [saved]
10:00:03  Neighbor (!5ec7e700)      voltage 12.988 V  (repeated by 2 nodes, -110 dBm from the last one, through the Internet)
10:00:03  other traffic of the mesh
...
```

Run it first without `--save` to see the nodes. Then repeat it with `--save` for each one of yours. In a terminal, write the identifier without its `!`, which means something else there. Ctrl+C stops it, and what was saved stays in `sensores-lora-1.jsonl`, in the session. Its [format](../session-format/README.md#lora-nodes) is published.

| Option | Without it |
|---|---|
| `--save a1b2c3d4`: a node to keep. It can be repeated, up to 64 times. | Nothing is kept |
| `--time 2h`: up to 24 hours | 30 minutes |

**Be patient.** A node sends what it measures every 30 minutes, unless it was configured otherwise.

The nodes of other people are also heard. They are shown and never kept: the session only says how many messages were not saved. Another computer that [looks](../remote-access.md) sees only the chosen ones. Texts, positions and the keys of the board never leave the program that reads it: of a text between people, only that there was other traffic is said.

What a message proves:

- The identifier and the name do not prove which node it is.
- **The signal is the one of the last hop.** If other nodes repeated the message, it says nothing about how the node itself is heard.
- The board can keep messages until somebody connects, so the first ones can be old. The file has both times: when the board received it, by its own clock, and when it reached the computer.
- The values come from the sensor of the node. Nobody compared them with an instrument.
- **A node that is not heard can be working.** It can be far, use other settings or not have measured yet.

## Problems

| What it says | What to do |
|---|---|
| What is connected to this port did not answer as a Meshtastic board | Check that the port is the one of the board, and that it has the Meshtastic firmware. |
| `/usr/bin/interpres-lora-reader` is not installed | Install the package `interpres-lora-reader`. |
| Region: not set | Choose it with the application of Meshtastic. |
| The board restarted | Check its supply and its cable. What was saved stays, and nothing starts again by itself. |
| It is INCOMPLETE | The reason is there. Every line of the file is whole. |
| Nothing arrives | Wait more than 30 minutes. Then check that both boards have the same region, preset and channel. With an RTL-SDR receiver, look at the [spectrum](radio.md) while the node transmits. |

Meshtastic® is a registered trademark of Meshtastic LLC. Interpres is not affiliated with it nor endorsed by it.
