<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Read radio sensors

For wireless thermometers, weather stations, soil sensors, some meters and the pressure sensors of tires. `rtl_433` knows hundreds of models, and yours may not be one of them.

**You need:** an RTL-SDR receiver with an antenna, the packages `rtl-sdr` and `rtl_433` [installed](../installation-pc.md#optional-programs), and `radio_sensors` [turned on](../installation-pc.md#turn-on-what-is-off).

**It only receives.** Never connect it by cable to a transmitter: that destroys the receiver.

## With Glossa

1. Open **Radio sensors**, and press **Prepare the receiver**.
2. Choose the frequency. Your sensor usually has it on its label: 433.92 MHz in most, 915 MHz in others from America.
3. Press **Start**, and wait. Many sensors transmit only every few minutes. Some do it at once if you take out their battery and put it back.
4. Look for your sensor in the list. Compare the values with its display to know which one is yours.
5. Turn on **Save** in its row. From then on its messages go to the session.

![Radio sensors in Glossa](../images/sessions-sensors-heard-1200.png)

## With the terminal

```bash
interpres-cli radio sensors rtlsdr-00000001/radio --time 10m
```

Then repeat it with the name of yours, as it was shown:

```bash
interpres-cli radio sensors rtlsdr-00000001/radio --time 1h --save Nexus-TH/92:1
```

## The sensors of others

You will also hear your neighbors. **Only what you choose is saved**, and the session does not say which others were near. Remote controls, keys and alarms are only counted. What you may receive and keep depends on the laws of each country.

## Can I trust the values?

- **Unverified** means that the message has no check of its content. Wait for the next one, and compare them.
- Two sensors can have the same identifier, and it can change with the battery. If yours disappears after you replace it, look for a new one of the same model.
- Compare the value with the display once. The scale comes from `rtl_433`.

## If you hear nothing

- **It does not mean that the sensor is off.** Wait ten minutes.
- Look at its frequency in the [spectrum](look-at-the-radio-spectrum.md) while it transmits. If something stands out there, the program does not know that model.
- Put the receiver nearer, but not together with the sensor, and check the antenna.

More in [the page about radio](../protocols/radio.md#sensors).
