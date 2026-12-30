<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Receive LoRa sensors

For a temperature, a battery or a voltage that is far away, such as in a greenhouse or a tank. One LoRa board measures there, and another one, connected to your computer, receives it. Both use the [Meshtastic](https://meshtastic.org) firmware.

**Nobody has done it with real boards yet.** It was tested with a simulated one.

**You need:** two boards with their antennas, such as the Heltec WiFi LoRa 32 V3, a sensor such as a BME280, a USB cable that carries data, the package `interpres-lora-reader` [installed](../installation-pc.md#optional-programs), and `lora_sensors` [turned on](../installation-pc.md#turn-on-what-is-off).

## Before anything else

1. **Connect the antenna of each board before giving it power, always.** Transmitting without it can damage the radio.
2. **Find out which frequencies and power your country allows.** The region that you choose decides them. Uruguay is not in the list of Meshtastic, and this manual suggests none: ask URSEC.
3. **The boards transmit by themselves**, as part of their mesh. Interpres never asks them to, and cannot prevent it. [More about it](../protocols/lora.md#your-board-can-transmit).

## Prepare the boards

Interpres changes nothing in a board. Use the tools of Meshtastic:

1. With its antenna connected, install the firmware in each board with the [official installer](https://flasher.meshtastic.org). Choose the exact model.
2. With the application of Meshtastic, choose the **same region**, the same preset of the radio and the same channel in both.
3. Give each one a name that you recognize, such as `Roof`.
4. In the board that measures, connect the sensor to the I2C pins that its documentation says, without power. Then turn on the environment metrics, in the settings of its telemetry module.
5. In the board of the computer, the role `CLIENT_MUTE` avoids repeating the messages of others.
6. Close the application, and disconnect it from the board. Only one program can use the port.

A board sends what it measures every 30 minutes, unless you choose another time. A shorter one uses more of a frequency that others share.

## With Glossa

1. Connect the board of the computer, press **Choose by protocol**, then **LoRa sensors**, and choose its serial port. **Check that it is the port of the board**: looking at it sends a few bytes, and another device would get them too.
2. Press **Look at the board**. Read what it says about its transmission and its region.
3. Choose the time and press **Start**. Then wait: the first values can take half an hour.
4. Turn on **Save** in the row of your node. From then on its messages go to the session.

![LoRa sensors in Glossa](../images/sessions-lora-heard-1200.png)

## With the terminal

```bash
interpres-cli bridges
interpres-cli lora show cp210x-usb1-4/uart0
interpres-cli lora sensors cp210x-usb1-4/uart0 --time 2h
```

Then repeat the last one with the identifier of your node, without its `!`:

```bash
interpres-cli lora sensors cp210x-usb1-4/uart0 --time 24h --save a1b2c3d4
```

## The nodes of others

You can also hear the nodes of other people. **Only the ones that you choose are saved**, and the session does not say which others were near. Texts and positions are never shown.

## Can I trust the values?

- Compare them once with the sensor next to you. Nobody has checked them.
- Neither the identifier nor the name proves which node it is.
- The first ones can be old: a board can keep messages until somebody connects.
- The signal is the one of the last node that repeated the message, not the one of yours.

## If you hear nothing

- **It does not mean that the node is off.** Wait more than half an hour.
- Check that both boards have the same region, preset and channel.
- Put them some meters apart, to know whether it is the distance.
- **No response from the board** usually means that the port is another one, or that the board has another firmware.

More in [the page about LoRa](../protocols/lora.md).

Meshtastic® is a registered trademark of Meshtastic LLC. Interpres is not affiliated with it nor endorsed by it.
