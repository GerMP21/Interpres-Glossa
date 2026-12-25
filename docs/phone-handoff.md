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
| Glossa on aarch64 | Compiles, and opens its window with QEMU and no screen: `just glossa-arm`. Not tried on a real aarch64 computer. |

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

## Kernel

Read in Nura's repository on 2026-12-25. [`kernel/oneplus6`](../kernel/oneplus6/README.md) has the detail and a script that checks a configuration.

| Kernel | USB host | Bridges |
|---|---|---|
| 7.1-rc1, the one of the images | **No.** Its description of the phone only has the USB port as a device | Useless without a host |
| 7.3.7, in the open request 10190 | Yes, described. Nobody of this project has tried it | MCP2221, CP2112, FTDI and CP210x are on |
| Ours: 7.3.7 with `interpres.config` | The same | Also CAN, CH341, PL2303, XR, CH341A by SPI and infrared |

- **The first thing to try is the kernel of the request, without changes.** If a bridge does not appear with it, no option of ours helps.
- Our fragment was applied with the kernel's own tools: it accepts all of it and turns on nothing else.
- **The kernel only loads modules signed when it was built**, since its lockdown is forced. The CH347 module cannot be added to an installed kernel, as DKMS does on the PC: it has to be compiled with ours.
- **Nura does not accept contributions made with generative AI**, not even in part. Nothing of this repository can be sent to it. If Germán wants to ask for the missing options, they have to write the request themself.
- J1939 and ISOBUS are decoded by the daemon, so `CONFIG_CAN_J1939` and `CONFIG_CAN_ISOTP` are not needed.

## What is different on the phone

- **It has more internal I2C buses than the PC**, with the power chip and the battery. The rules only give access to known USB bridges, so they stay out of reach. `tests/bench/check-internal-buses` checks it by permissions, without opening any.
- With OpenRC, as in the images with Sxmo, the services are the ones of `packaging/openrc`. `just alpine-package-test` starts them in a virtual machine.
- The phone gives no 5 V to a bridge. It needs a hub with its own supply.

## Pending

| Question | Change |
|---|---|
| Does a bridge appear through a powered hub? | `op6-401` |
| Does USB host work with the newer kernel? | `op6-401` |
| Do `sigrok-cli` and its firmware work on aarch64? | `op6-404` |
| Is Glossa smooth on the Adreno 630, and how does it look? | `op6-405` |
