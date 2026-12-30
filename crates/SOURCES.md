<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Where the data and formats of others come from

The decoders have [their own list](interpres-decoders/SOURCES.md). This one covers the other crates. Code is never copied, translated or ported from a GPL or LGPL project. A change that adds data or a format that we did not invent adds its source here.

## Formats and interfaces

| Module | Source |
|---|---|
| `interpres-common/src/capture.rs` | [Format of `.sr` files, version 2](https://sigrok.org/wiki/File_format:Sigrok/v2), in the wiki of sigrok, and [APPNOTE](https://pkware.cachefly.net/webdocs/casestudies/APPNOTE.TXT) of PKWARE for ZIP files. |
| `interpres-common/src/btsnoop.rs` | The manual page `btsnoop(7)` of BlueZ. |
| `interpres-common/src/session.rs`, `package.rs` | Ours: [`docs/session-format`](../docs/session-format/README.md). |
| `ble-capture/src/filter.rs` | Bluetooth Core Specification 5.4, volume 4, part E, and volume 3, part A: commands, events and L2CAP. `btsnoop(7)`: kinds of packets of the monitor. |
| `ble-capture/src/monitor.rs` | The manual page `hci(7)`, and the public header `linux/sock_diag.h` for one position. |
| `interpres/src/infrared.rs` | [LIRC of the kernel for programs](https://docs.kernel.org/userspace-api/media/rc/lirc-dev-intf.html), and the numbers of the public header `linux/lirc.h`. |
| `interpres-common/src/infrared.rs` | The manual page `ir-ctl(1)` of v4l-utils: its text for pulses and spaces. |
| `interpres/src/pwm.rs` | The public header `linux/pwm.h` of Linux: the requests, the structure and what each field means. What the driver of the Pico does with them was observed on 2026-12-28 with Linux 7.3.9 and its emulator. |
| `interpres/src/onewire/netlink.rs` | [Communication with 1-Wire over the connector](https://docs.kernel.org/w1/w1-netlink.html), in the documentation of Linux, and the numbers of the public headers `linux/connector.h` and `linux/netlink.h`. That document does not give the numbers of the messages nor what a reset without devices returns, and it does not say that its command to search leaves the bus locked: all of it was observed on 2026-12-28 with Linux 7.3.9 in the VM. |
| `interpres/src/wifi/kernel.rs` | Numbers of the public headers `linux/netlink.h`, `linux/genetlink.h` and `linux/nl80211.h`. |
| `interpres/src/capture.rs` and the other users of `sigrok-cli` | What version 0.7.2 answers when it runs, also with its driver `ols` against the emulator of the Pico: how many bytes and samples arrive, and that it waits forever without them. |
| `interpres/src/radio/sensors.rs`, `interpres-common/src/sensors.rs` | What `rtl_433` 25.12 answers when it runs: the names of its fields, from the first line of `-F csv` with `-C si`. What `mic` and `battery_ok` mean is in its [data format](https://triq.org/rtl_433/DATA_FORMAT.html). Its code was not read. |
| `interpres/src/lora.rs`, `interpres-common/src/lora.rs` | Ours: the lines that `helpers/lora-reader` writes, as [`docs/api.md`](../docs/api.md) and the design of `pc-513` describe them. The definitions of Meshtastic and the code of the helper are GPL-3.0, and are not used here. |
| `interpres/src/radio.rs` | What `rtl_test` and `rtl_power` 2.0.3 answer when they run. The ranges of the tuners are in the tables below. |

## Tuners of radio receivers

What each one usually reaches, in `interpres/src/radio.rs`. They are not promises of a manufacturer: a unit can reach a little more or less.

| Tuner | MHz | Source |
|---|---|---|
| Elonics E4000 | 52 to 1100 and 1250 to 2200. The gap changes with each unit. | [Osmocom](https://osmocom.org/projects/rtl-sdr/wiki/Rtl-sdr) and [MathWorks](https://www.mathworks.com/help/comm/rtlsdrradio/ug/rtlsdr-radio-parameters-and-supported-ranges.html) |
| Fitipower FC0012 | 22 to 948.6 | The same |
| Fitipower FC0013 | 22 to 1100 | The same |
| FCI FC2580 | 146 to 308 and 438 to 924 | The same |
| Rafael Micro R820T, R820T2, R860 | 24 to 1766 | The same |
| Rafael Micro R828D | 24 to 1766 | [RTL-SDR Blog](https://www.rtl-sdr.com/about-rtl-sdr/), for its V4 receiver |

## Read in the code of GPL and LGPL programs

These were read in the source of Linux, which is GPL-2.0, and of GTK, which is LGPL-2.1 or later. What was taken are facts, such as a limit or the error that a driver returns, and no code.

| Where | What was read | What was taken |
|---|---|---|
| `interpres/src/bridges.rs`, I2C limits | `hid-mcp2221`, `hid-cp2112` | Clock, longest messages, and the error when nobody answers |
| `interpres/src/bridges.rs`, serial errors | `ftdi_sio`, `cp210x`, `ch341`, `xr_serial` and `cdc-acm` of Linux 6.18, on 2026-12-27 | Which ones count framing, parity and overrun errors, and with which settings |
| `interpres/src/adc.rs` | The interface of IIO, in `Documentation/ABI/testing/sysfs-bus-iio` | The names of the files, and that the offset is added before multiplying by the scale |
| `interpres/src/i2c.rs` | `i2c-dev`, `i2c-core-base` | What happens to an open bus when its bridge is unplugged |
| `interpres/src/bridges.rs`, SPI limits of the CH341A | `spi-ch341`, `spidev` | Modes, longest transfer, and that it cuts longer ones |
| `interpres/src/bridges.rs`, CH347 | The driver of `kernel/ch347`, by Alexey Starikovskiy, with our patches | Clocks, modes and longest messages |
| Design of `ble-capture`, on 2026-12-23 | `net/bluetooth/hci_sock.c` | Which capability the monitor channel needs and that it only delivers copies |
| `interpres/src/infrared.rs` | `lirc_dev`, `rc-core-priv` | The longest code that it takes: 1023 times and 1 s |
| USB power warning (`pc-216`) | `drivers/usb/core/hub.c` | When the kernel counts an overcurrent |
| Glossa | Some widgets of GTK 4.24 | How they behave, to find mistakes in our screens |

Many of these limits belong to the driver and not to the chip, so no datasheet can confirm them. The API tells the user that they come from the driver.

## Facts of the bridges

What `interpres/src/bridges.rs` says besides the limits of the drivers. Without a source, it says that the fact is not known.

| Fact | Source |
|---|---|
| MCP2221: 10 bits, and from 3.0 to 5.5 V | [Datasheet of the MCP2221A](https://www.farnell.com/datasheets/2182406.pdf), Microchip |
| CP2112: its pins accept 3.3 V and 5 V, with a highest input of 5.8 V if its VIO is over 2.2 V | [Datasheet of the CP2112](https://mouser.com/pdfdocs/CP2112.pdf), Silicon Labs, revision 1.2 |
| Pico USB I/O Board: clocks, modes, longest transfers, errors, 12 bits and its channels, 3.3 V, pins, the one that is only an output, slowest serial speed, serial errors, firmware 0.15, drivers and names | Its [`INTEGRATION.md`](https://github.com/GerMP21/pico-io-bridge/blob/a287892/INTEGRATION.md), at the commit `a287892` of 2026-12-28. Nothing of its module was copied, and nobody has checked it with a real board |
| Reason for the lack of edges | The drivers `hid-mcp2221` and `hid-cp2112`, and our module for the CH347 |

## USB identifiers

`interpres/src/bridges.rs` first took them from the kernel drivers. They were confirmed in other sources on 2026-12-24.

| Identifier | Confirmed in |
|---|---|
| `04d8:00dd` | [Datasheet of the MCP2221A](https://www.farnell.com/datasheets/2182406.pdf), Microchip, registers 1-5 to 1-8 |
| `10c4:ea90` | [AN495](https://www.silabs.com/documents/public/application-notes/an495-cp2112-interface-specification.pdf), Silicon Labs |
| `10c4:ea60`, `ea61`, `ea70`, `ea71` | [AN721](https://www.silabs.com/documents/public/application-notes/AN721.pdf), Silicon Labs |
| `10c4:ea63` | The public list [usb.ids](http://www.linux-usb.org/usb-ids.html) |
| `10c4:ea7a`, `ea7b` | **Not found** outside the kernel driver |
| `0403:6001`, `6010`, `6011` | [TN_104](https://www.ftdichip.com/old2020/support/Documents/TechnicalNotes/TN_104_Guide%20to%20Debugging_Customers_Failed_Driver_%20Installation_%20on_%20Windows.pdf), FTDI |
| `0403:6014`, `6015` | usb.ids |
| `1a86:5512`, `5523`, `7522`, `7523` | usb.ids |
| `0bda:2832`, `0bda:2838` | usb.ids. The first one was also seen in a real receiver. |
| `0471:0815` | usb.ids, as a receiver. That it also sends is only in the kernel driver, which calls it a transceiver. |
| `1a86:55d3` | Lists of the Windows driver of WCH for the CH343, made by others |
| `1a86:55db`, `55dd` | [Datasheet of the CH347](https://bitsavers.mirrorservice.org/components/wch/_dataSheets/CH347DS1.PDF), WCH: modes 1 and 3 |
| `04e2:1410` | [Datasheet of the XR21V1410](https://www.maxlinear.com/XR21V1410), Exar |
| `04e2:1424` | [Datasheet of the XR21B1424](https://www.maxlinear.com/XR21B1424), MaxLinear |
| `04e2:1400` to `1403`, `1411`, `1412`, `1414`, `1420`, `1422` | usb.ids |
| `1209:2323`, `ca01` | [pid.codes](https://pid.codes/1209/), which assigns them |
| `1d50:606f`, `608c`, `608d` | [List of Openmoko](https://github.com/openmoko/openmoko-usb-oui), which assigns them |
| `0925:3881`, `08a9:0014` | usb.ids, as the products that the analyzers imitate |
