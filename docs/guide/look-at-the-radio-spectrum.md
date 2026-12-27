<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Look at the radio spectrum

For questions such as: does this remote control transmit, at which frequency, and does something else use it.

**You need:** an RTL-SDR receiver with an antenna, the package `rtl-sdr` [installed](../installation-pc.md#optional-programs), and `radio_spectrum` [turned on](../installation-pc.md#turn-on-what-is-off).

**It only receives.** Never connect it by cable to a transmitter, such as a handheld radio: that destroys the receiver.

## With Glossa

1. Open **Radio spectrum**, and press **Prepare the receiver**.
2. Choose **Remote controls and sensors of 433 MHz**, and press **Start**.
3. Hold the button of the remote control for some seconds, one or two meters away.
4. Look at **Frequencies that stood out**. Release the button: the line that moves falls, and the highest level stays.

![A spectrum in Glossa](../images/sessions-spectrum-measured-1200.png)

## With the terminal

```bash
interpres-cli radio spectrum rtlsdr-00000001/radio --from 433M --to 435M --time 30s
```

`interpres-cli bridges` says the name of your receiver.

## Is it real?

| Check | A real signal | A false one |
|---|---|---|
| Turn off what transmits | It disappears | It stays |
| Start the range 0.3 MHz higher | It stays at its frequency | It moves with the range |
| Use a lower gain | It falls | It disappears, or falls much more |

`?` marks where the receiver itself usually produces one.

## If you see nothing

- **That does not mean that nothing transmits.** A press shorter than a sweep can be missed. Use a narrow range and hold the button.
- Look at 315 MHz too. Many remote controls use it.
- Check the antenna, and that the tuner reaches that frequency.

The levels are relative: they are good to compare two places with the same receiver, antenna and gain, and not to say how much power something has. More in [the radio spectrum](../protocols/radio.md).
