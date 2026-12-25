<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Installation

Nothing is published yet, so you compile the packages from this repository. **Nothing has been accepted on real hardware yet.**

| Computer | Guide |
|---|---|
| Arch Linux, CachyOS and others with pacman | This page, and [the complete one](docs/installation-pc.md) |
| OnePlus 6 with Nura | [Installation on the phone](docs/installation-phone.md) |

## On a PC

You need Docker, about 10 GB of disk and an Internet connection. From the root of the repository:

```bash
packaging/arch/build
sudo pacman -U target/packages/interpres-0*.pkg.tar.zst target/packages/interpres-cli-*.pkg.tar.zst target/packages/glossa-*.pkg.tar.zst
sudo systemctl enable --now interpres
```

Disconnect any bridge that was already connected, and connect it again. Then check:

```bash
interpres-cli status    # the daemon runs
interpres-cli bridges   # your bridge is in the list
glossa                  # the application
```

- For a computer without a screen, use `packaging/arch/build --without-glossa` and leave `glossa` out.
- CAN, Modbus reading, the CH347, the network API, the capture of Bluetooth traffic and infrared are off. [Turn on](docs/installation-pc.md#turn-on-what-is-off) only what you need.
- Before connecting to a machine, read the [safety guide](docs/safety.md).

To update, repeat the same commands and then run `sudo systemctl restart interpres`. To remove it, run `sudo pacman -R interpres interpres-cli glossa`. Your sessions stay in `/var/lib/interpres/sessions`.

If something fails, see [If it does not start](docs/installation-pc.md#if-it-does-not-start) and the [errors](docs/errors.md).
