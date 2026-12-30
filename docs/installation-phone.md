<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Installation on the OnePlus 6

For Nura, formerly postmarketOS, with systemd or OpenRC. **Nobody has followed this page on a phone yet.** The packages were installed only in a virtual machine with Alpine and OpenRC, on a PC.

> **With the usual kernel of Nura the phone cannot use USB bridges**, because its port only works as a device. Bluetooth, WiFi and the network do not depend on that.

## Compile

Nothing is published yet, so you compile the packages from this repository. On a computer with the same processor as the phone, and Docker:

```bash
packaging/alpine/build
```

It leaves a signed repository in `target/alpine`. On a normal PC the packages are for a PC: they are useful to test, but not for the phone. For the phone, use `pmbootstrap` with the recipe `packaging/alpine/interpres`.

## Install

Copy the directory to the phone, for example to `/home/user/interpres`. Then, on the phone:

```bash
doas cp interpres/interpres-test.rsa.pub /etc/apk/keys/
echo /home/user/interpres | doas tee -a /etc/apk/repositories
doas apk update
doas apk add interpres interpres-cli glossa
```

Start it with the phone. With OpenRC, as in Sxmo:

```bash
doas rc-update add interpres
doas rc-service interpres start
```

With systemd, as in Phosh, GNOME and Plasma:

```bash
doas systemctl enable --now interpres
```

Check it with `interpres-cli status`.

## Connect a bridge

The phone gives no 5 V. Use a USB-C hub **with its own supply** and connect the bridge to the hub. If it was connected before installing, disconnect it once.

## Optional packages

| Package | For |
|---|---|
| `interpres-logic-analyzer` | The [logic analyzer](protocols/logic-analyzer.md). It installs sigrok, which is only in the testing repository of Alpine |
| `interpres-radio` | The [radio receiver](protocols/radio.md). It installs `rtl-sdr` and `rtl_433` |
| `interpres-lora-reader` | The [LoRa sensors](protocols/lora.md). It is ours, but under the GPL |
| `bluez` | [Bluetooth](protocols/ble.md) |
| `networkmanager` | [WiFi](protocols/wifi.md) networks |

To [record the traffic of a Bluetooth device](protocols/ble.md#record-the-traffic-of-a-device) with OpenRC, also start its reader:

```bash
doas rc-service interpres-ble-capture start
```

## Turn on what is off

The same functions are off as [on the PC](installation-pc.md#turn-on-what-is-off). Change `/etc/interpres/flags.toml` and restart the service. The [CH347](bridges.md#ch347) also needs a kernel compiled with its module.

## Update and remove

```bash
doas apk upgrade interpres interpres-cli glossa
doas apk del interpres interpres-cli glossa
```

Neither deletes your sessions, which are in `/var/lib/interpres/sessions`. An update does not restart the daemon, so it does not interrupt a capture.
