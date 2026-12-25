<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# What the phone changes need

For `op6-401` to `op6-408`. It says what the PC already proved for the phone, and what nobody knows yet. **Nothing here was tried on a phone.**

## What compiles

Checked on 2026-12-25, with `just phone-test`.

| Check | Result |
|---|---|
| Daemon, CLI and reader of Bluetooth traffic for `aarch64-unknown-linux-musl`, with `cargo-zigbuild` | They compile, and are static programs |
| Tests of the decoders, the common crate, the client library and the reader, emulated with QEMU | 139 passed |
| The same programs with Rust, musl, D-Bus and polkit of Alpine edge, on x86_64 | They compile, and 499 tests passed |
| Tests of the daemon and the CLI on aarch64 | **Not run.** They start other programs, which QEMU cannot do without changing the kernel of the computer. |
| Glossa on aarch64 | **Not compiled.** It needs an aarch64 computer, or the phone. |

## Dependencies in Alpine edge

Seen on 2026-12-25.

| Package | Version | For |
|---|---|---|
| `rust`, `cargo` | 1.100.1 | Compiling. It is the same version as on the PC. |
| `cargo-auditable` | 0.7.7 | The list of dependencies inside each program |
| `dbus`, `polkit` | 1.16.6, 128 | The daemon. There is also `polkit-elogind`, for the systems without systemd. |
| `gtk4.0-dev`, `libadwaita-dev`, `blueprint-compiler` | 4.24.2, 1.10.0, 0.22.2 | Glossa |
| `bluez`, `networkmanager` | 5.88, 1.58.1 | Optional: Bluetooth and WiFi |
| `sigrok-cli`, `sigrok-firmware-fx2lafw-bin` | 0.7.2, 0.1.7 | Optional: logic analyzer. **Only in the testing repository.** |

On Alpine the daemon links the library of C and `libgcc_s`, and nothing else, so its package needs `libgcc`.

## Kernel options

The drivers that the daemon uses. The second column is what the PRD found in Nura's configuration for the kernel 6.11; **`op6-402` must look at the current one.**

| Option | In Nura's 6.11 | Without it |
|---|---|---|
| `CONFIG_I2C_CHARDEV`, `CONFIG_GPIO_CDEV`, `CONFIG_IIO`, `CONFIG_SPI_SPIDEV` | On | |
| `CONFIG_USB_ACM`, `CONFIG_USB_SERIAL_FTDI_SIO`, `CONFIG_USB_SERIAL_CP210X` | On | |
| `CONFIG_HID_MCP2221`, `CONFIG_HID_CP2112` | Missing | No I2C, GPIO or ADC with these bridges |
| `CONFIG_CAN`, `CONFIG_CAN_RAW`, `CONFIG_CAN_DEV`, `CONFIG_CAN_NETLINK`, `CONFIG_CAN_CALC_BITTIMING`, `CONFIG_CAN_GS_USB` | Missing | No CAN |
| `CONFIG_USB_SERIAL_CH341`, `CONFIG_USB_SERIAL_PL2303`, `CONFIG_USB_SERIAL_XR` | Missing | No ports with these adapters |
| `CONFIG_SPI_CH341` | Missing | No SPI with a CH341A |

J1939 and ISOBUS are decoded by the daemon, so `CONFIG_CAN_J1939` and `CONFIG_CAN_ISOTP` are not needed. `CONFIG_CAN_VCAN` and `CONFIG_CAN_VXCAN` are only for the tests.

The module of the CH347 is built as `kernel/ch347/README.md` says. It was loaded on x86_64 only. Nura publishes no package with the headers of its kernel, so `op6-403` has to compile it with the kernel.

## What is different on the phone

- **It has more internal I2C buses than the PC**, with the power chip and the battery. The rules only give access to known USB bridges, so they stay out of reach. `op6-404` must check it by permissions, without opening any.
- The service is only for systemd. OpenRC needs its own script, which gives `CAP_NET_ADMIN` to a user that is not root, and another one for the reader of Bluetooth traffic.
- The phone gives no 5 V to a bridge. It needs a hub with its own supply.

## Pending

| Question | Change |
|---|---|
| Does a bridge appear through a powered hub? | `op6-401` |
| Which options does the current kernel have? | `op6-402` |
| Does Nura accept them, or is the own kernel needed? | `op6-402` |
| How does OpenRC start the daemon with one capability? | `op6-404` |
| Do `sigrok-cli` and its firmware work on aarch64? | `op6-404` |
| Is Glossa smooth on the Adreno 630, and how does it look? | `op6-405` |
