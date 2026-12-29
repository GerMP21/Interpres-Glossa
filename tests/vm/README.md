<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Tests in a virtual machine

They check what a container cannot: the kernel's own interfaces, systemd, udev, polkit and BlueZ, with devices that the kernel simulates.

```bash
just vm-test                  # everything
just vm-test can ble          # the cases with that in their name, after `check-runner`
tests/vm/run COMMAND          # any command as root, in a VM that then disappears
VM_SYSTEMD=1 tests/vm/run COMMAND   # the same, as a service of the VM's systemd
VM_KERNEL=6.18.68-1-cachyos-lts tests/vm/run uname -r
just dkms-test                # the CH347 module with the real DKMS
just alpine-package-test      # the packages of the phone, in Alpine with OpenRC
```

- **Nothing reaches this computer.** The VM boots the installed kernel and sees the files of the host read-only. What it writes and the modules it loads stay in its memory. It has no network.
- **One at a time, and never while something compiles.** It takes 1 GB and two processors, and refuses to start with less than 3 GB available.
- The exit code is the one of the command, 124 on timeout and 125 if the VM failed before the end. `check-runner` proves it with a crash and a hang.
- `build` compiles what the cases install. `build-tools` compiles `canplayer` and `btvirt`, which belong to other projects, are GPL and only run as separate programs here.
- `build-pico` downloads and compiles the firmware of the Pico as a program of this computer, and its kernel module. `build` calls it. They belong to [another project](https://github.com/GerMP21/pico-io-bridge), and only the VM uses them.
- A case that could not check something says it with `note:`.

## Cases

| Case | What is real | What is simulated |
|---|---|---|
| `1-service` | systemd, polkit, D-Bus, the unit and its privileges, the return after a crash | |
| `2-permissions` | udev rules and permissions of the nodes (PRU-23) | USB serial ports of `dummy_hcd` |
| `3-hotplug` | The notices of the kernel, twenty times, in the CLI and in the window of Glossa | The same |
| `4-i2c` | `i2c-dev` and SMBus: scan, reads, writes, interactive syntax, BME280 | The chip of `i2c-stub` |
| `4-password` | A login over SSH, PAM, polkit and its text agent: a wrong password writes nothing | The chip of `i2c-stub` |
| `5-gpio` | The GPIO character device: levels, outputs, release after a kill, changes | `gpio-sim` |
| `5-infrared` | `/dev/lirc`: a code recorded whole, and sent once as another program hears it | `rc-loopback`, a transceiver that hears itself |
| `6-can` | SocketCAN: reception, lost frames, replay with can-utils | `vxcan` and `vcan` |
| `7-ble` | BlueZ: scan, read, notifications; the capture through its own service | Two radios of `btvirt` |
| `8-mcp2221` | The driver `hid-mcp2221` and raw I2C transfers | The bridge, in `guest/mcp2221.py` |
| `9-ch347` | The [modules](../../kernel/ch347/README.md) loaded and unloaded one hundred times | Nothing. There is no bridge, so they do no work |
| `10-pico` | The driver `pico-io` and those of Linux for DLN2 and serial ports, over USB/IP: every bus of the board, except the ones of the next rows | The board: its own firmware, compiled for a computer, with simulated pins |
| `12-pico-pwm` | The node of PWM: what the board says that its pins do, a shared period, and that Linux stops the signal if the client or the daemon are killed | The same board |
| `13-pico-logic` | The analyzer of the Pico with the real `sigrok-cli`, which loses samples if the computer is very busy: a capture that Interpres calls incomplete is repeated, up to five times, and said | The same board |
| `14-pico-guide` | The commands of [With only a Raspberry Pi Pico H](../../docs/guide/with-a-raspberry-pi-pico.md), and that its LED goes low. The emulator does not join the PWM pins, so the count of its pulses is not checked | The same board |
| `11-pico-onewire` | 1-Wire through netlink with two thermometers, and how many times the bus is reset | The same board |

The daemon refuses the simulated I2C, GPIO, infrared and CAN nodes, because they belong to no USB bridge, and `2-permissions` and `6-can` check that it does. For the other cases, `crates/interpres/examples/simulated-buses.rs` runs the same daemon with a copy of sysfs that says that they do. Release builds cannot contain it.

## The emulated MCP2221

An experiment of a day, done on 2026-12-25: `uhid` can give the kernel's driver an MCP2221 made of software. **It works.** The driver accepts it and creates its I2C adapter, and Interpres scans, reads, writes and divides long transfers with it.

It proves that our calls suit the driver. It says nothing about voltages, clocks, or how a real MCP2221 fails.

## Limits

Nothing here replaces the [bench](../bench/README.md): there is no electricity, timing or real firmware.
