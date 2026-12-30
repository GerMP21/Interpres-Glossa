<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Installation on a PC

For Arch Linux, CachyOS and others that use pacman. **Nothing is published yet**, so you compile the packages from this repository. You need Docker, about 10 GB of disk and an Internet connection.

## Compile

```bash
packaging/arch/build
```

It compiles in a clean container, limited to two processors and 4 GB of memory, and leaves the packages in `target/packages`. The application takes the longest: it compiles the bindings of GTK. Without it:

```bash
packaging/arch/build --without-glossa
```

## Install

```bash
sudo pacman -U target/packages/interpres-0*.pkg.tar.zst target/packages/interpres-cli-*.pkg.tar.zst
sudo pacman -U target/packages/glossa-*.pkg.tar.zst
sudo systemctl enable --now interpres
```

| Package | Content | Needed for |
|---|---|---|
| `interpres` | The daemon, its service and its permissions | Everything |
| `interpres-cli` | The [command line](cli.md) | Terminals, SSH and scripts |
| `glossa` | The [application](glossa.md) | Working with windows |
| `interpres-ch347-dkms` | Kernel modules, **experimental** | SPI, I2C and GPIO of the [CH347](bridges.md#ch347) |

The daemon does not need the others, so a computer without a screen can have only the first two.

If a bridge was already connected, disconnect it and connect it again: its permissions are given at that moment. Then check it:

```console
$ interpres-cli status
Interpres 0.1.0-dev is running (API 1.0)
$ interpres-cli bridges
```

You belong to no special group and need no `sudo` to use it. [Permissions](security.md) explains who can do what, and what to install in niri so that writes can ask for your password.

## Optional programs

| Package | Without it |
|---|---|
| `sigrok-cli` and `sigrok-firmware-fx2lafw` | No [logic analyzer](protocols/logic-analyzer.md) |
| `rtl-sdr` | No [radio receiver](protocols/radio.md). It also stops the television driver from taking it |
| `rtl_433` | No [radio sensors](protocols/radio.md#sensors). They need `rtl-sdr` too |
| `interpres-lora-reader` | No [LoRa sensors](protocols/lora.md). It is ours, but under the GPL, and is compiled with the others |
| `bluez` | No [Bluetooth](protocols/ble.md) |
| `networkmanager` | No [WiFi](protocols/wifi.md) networks |

Except the reader of LoRa, they are programs of other projects. All are separate, with their own licenses.

## Turn on what is off

Listening to CAN, reading from Modbus, the CH347, the Raspberry Pi Pico, the network API, the capture of Bluetooth traffic, infrared, the radio spectrum, the radio sensors and the LoRa sensors are off. Remove the `#` of the line in `/etc/interpres/flags.toml`, change it to `true` and restart the service:

```bash
sudo systemctl restart interpres
```

Read the page of its protocol first. On machinery, only an isolated adapter is safe.

## Update

Compile and install again. Your settings and sessions stay. If pacman leaves a `flags.toml.pacnew`, compare it with yours. The daemon that is running does not change until you restart it, so an update does not interrupt a capture.

## Remove

```bash
sudo pacman -R interpres interpres-cli glossa
```

**Your sessions are not deleted.** They stay in `/var/lib/interpres/sessions`, which only an administrator can read. [Export](sessions.md#export-a-session) the ones that you need before removing the program, or delete that directory if you want none. A changed `flags.toml` stays as `flags.toml.pacsave`.

## If it does not start

```bash
systemctl status interpres
journalctl -u interpres -n 50
```

A mistake in `flags.toml` stops it, and the last line says which one.
