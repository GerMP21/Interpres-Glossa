<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: GPL-2.0-only
-->

# CH347 modules

SPI, I2C and GPIO of the CH347T for Linux. The kernel only has a driver for its serial port.

**Nobody has used these modules with a bridge yet, with or without our patches.** They compile, and `tests/vm` loads and unloads them one hundred times on both kernels, which only proves that they fit. A mistake in a kernel module can freeze the computer or lose data. The first use with a bridge belongs in a virtual machine.

## Origin

| | |
|---|---|
| Original | <https://github.com/aystarik/ch347_vcp> |
| Commit | `a81c3edc876bd8a89c120f392c3837815e5a667e`, 2025-12-24 |
| Author | Alexey Starikovskiy |
| License | GPL-2.0-only. Every C file says so, and `src/LICENSE` has the text. |

`src/` is an unchanged copy. Everything that we change is in `patches/`.

## Patches

Found by reading the code on 2026-12-24. The original does not compile for current kernels.

| Patch | Problem in the original |
|---|---|
| `0001` | After a timeout, it copies an old answer that can be longer than the buffer. It frees memory twice if there is not enough. It follows a null pointer if the bridge is unplugged during a transfer. |
| `0002` | An answer can reach the wrong bus, or be taken for the answer of the next request. |
| `0003` | **It never activates CS in SPI.** It ignores its errors and cuts writes over 64 KiB. |
| `0004` | It creates no SPI device, so somebody has to write one as root. |
| `0005` | **Each I2C read returns one byte more than requested, and one longer than 63 bytes ends with invented zeros.** It has no repeated start, and says that a device is there after an empty read. It lets sensor drivers send traffic to the circuit. |
| `0006` | **A GPIO output starts with the previous level instead of the requested one.** Errors are lost. It offers the pins of SPI and I2C as if they were free. |

These limits remain:

- I2C moves 63 bytes at most in a read and 62 in a write.
- The clock of I2C is a parameter of the module, 100 kHz by default.
- `0x55de`, which is thought to be the CH347F, is not in its table. It has to be confirmed with one.

These doubts need the bridge:

- What it answers when an I2C address does not acknowledge. If it answers less than expected, each absent address takes one second.
- Whether it needs the STOP that we send after a failed write.
- Whether its firmware checks the header of each answer. The driver does not.

## Check that it compiles

```bash
kernel/ch347/check-build
```

It applies the patches to a copy and compiles it for every installed kernel with headers, with the compiler of each one: clang for `linux-cachyos` and GCC for `linux-cachyos-lts`. It installs and loads nothing. Repeat it after each kernel update.

## Install

It needs the packages `dkms` and the headers of each kernel. `just dkms-test` follows these commands in a disposable VM; it passed on 2026-12-25 with 7.3.9 and LTS 6.18.68. Nobody has done it with a real bridge.

```bash
sudo cp -r kernel/ch347 /usr/src/interpres-ch347-20251224.1
sudo dkms install interpres-ch347/20251224.1
```

## Remove

Disconnect the bridge first.

```bash
sudo modprobe -r spi-ch347 i2c-ch347 gpio-ch347 mfd-ch347
sudo dkms remove interpres-ch347/20251224.1 --all
sudo rm -r /usr/src/interpres-ch347-20251224.1
```

If the computer does not start well, choose the other kernel in the boot menu, or add `module_blacklist=mfd_ch347` to its command line, and remove it from there.

## Share the patches

Nothing has been sent to the author. Once the bench confirms them, they can be offered as a pull request, one for each patch. Germán decides when.
