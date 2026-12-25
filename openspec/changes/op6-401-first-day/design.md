# Design

## Context

According to the PRD, the sdm845-mainline fork supports USB host since 2026-12-06 through a USB-PD data role swap, but the phone gives no 5 V. Only the 6.11 configuration of Nura's package could be read, from a mirror that is no longer updated. The kernel has no MCP2221 driver yet, so on this day only its serial port and its presence on USB can be tested.

Nura's repository could be read on 2026-12-25. **Its current package, 7.1-rc1, fixes the port as a device, so USB host cannot work with it.** The fork's 7.3.7 has the controller of the port, and a request that updates Nura to it is open. The MCP2221 is already on in both.

## Goals / Non-Goals

**Goals:**

- Know in one day whether USB host works and with which hub.
- Leave exact versions, so that a later failure can be compared.

**Non-Goals:**

- Installing Interpres, compiling a kernel or repairing what fails.

## Decisions

### Unlocking erases the phone, so Germán does it

The guide explains each step and what is lost. No script runs it.

### Fixed order: Nura, USB host, BLE, NFC

If USB host fails, the rest does not matter yet.

### Test with both kernels

The original one is expected to fail. `mrtest`, Nura's own tool, installs the kernel of the open request, so the phone is not judged by a kernel that cannot do it.

### Only standard tools

`lsusb`, `dmesg`, `bluetoothctl` and `/proc/config.gz`. No scan of the internal I2C buses, for any reason.

## Risks / Trade-offs

- [No hub accepts the role swap] → Try at least two different ones and the OnePlus 6T's documentation; if none works, stop the phone stage and tell Germán, while the PC version continues.
- [The unit sold cannot be unlocked] → Check the model and carrier before buying and on arrival, within the return period.
