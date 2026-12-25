<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# First day with the phone

It answers one question: **can a OnePlus 6 be the tool?** Do it as soon as it arrives, within the return period. Commands checked on 2026-12-25 against Nura's documentation and packages. **Nobody has followed this guide on a phone yet.**

The results go in a copy of the [table at the end](#results).

## The answer known so far

Read in the sources on 2026-12-25:

- **USB host does not work with the kernel that Nura installs today.** Its package, 7.1-rc1, fixes the port as a device: `dr_mode = "peripheral"`. Nura's wiki also lists USB OTG as broken.
- It should work with the version 7.3.7 of the same fork, which has the controller of the port since 2026-12-06. An [open request](https://gitlab.nura.eco/nura/pmaports/-/merge_requests/10190) updates Nura to it. Until it is accepted, this guide installs its kernel by hand.
- The phone still **gives no 5 V**. The hub needs its own supply.

So the first test below should fail with the original kernel, and that is not a reason to return the phone.

## Before buying

- OnePlus 6, models A6000 or A6003. **Not the one of T-Mobile**, which needs a code from its maker to be unlocked.
- Ask the seller whether *OEM unlocking* can be turned on in the developer options. If it is grey, it is locked to a carrier.
- Two USB-C hubs or docks of different makers with a USB-C input for a charger (USB-PD), and their charger. The phone asks to be the host through USB-PD, and not every hub accepts it.
- An MCP2221 board, a USB-C cable for data and a USB meter that shows volts.

## 1. Unlock and install

**This erases everything in the phone**, and only Germán does it. No script runs it.

1. In Android, install every update. Nura takes the firmware of the modem and the WiFi from there.
2. Tap seven or more times on *Settings, About, Build number*. In *System, Developer options*, turn on *OEM unlocking*.
3. Turn it off, disconnect it, and hold *Power* and *Volume up* until `START` appears. Connect it to the PC.
4. Run `fastboot oem unlock`, read the screen and confirm.
5. Download the newest [image of `v26.12` with Phosh](https://images.nura.eco/bpo/v26.12/oneplus-enchilada/phosh/) and check its sum. Follow the [installation page](https://wiki.nura.eco/wiki/OnePlus_6_(oneplus-enchilada)) for the exact `fastboot` commands, which include `fastboot erase dtbo`. Without that one, it does not start.
6. Restart it with `fastboot reboot`, never with the button.

On the phone, or through SSH, write down:

```bash
cat /etc/os-release
uname -r
apk info -v | grep -E '^linux-(postmarketos|nura)'
```

## 2. USB host

This decides everything else. If it fails with both hubs and both kernels, stop.

```bash
sudo apk add usbutils
cat /sys/class/typec/port0/data_role /sys/class/typec/port0/power_role
cat /sys/class/usb_role/*/role
```

1. Connect the charger to the hub, the hub to the phone, and the MCP2221 to the hub.
2. The data role must be `[host]`, or `host`. A missing `port0` means that this kernel has no controller for the port.
3. `lsusb` must show `04d8:00dd`, and `ls /dev/ttyACM*` one port.
4. Measure the voltage of a port of the hub. It must be between 4.75 and 5.25 V, also after connecting the board.
5. Disconnect the board and connect it again five times. `sudo dmesg | tail` must show each time, without errors of `dwc3` or `tcpm`.

If the role stays in `device`, ask for the change once and look again:

```bash
echo host | sudo tee /sys/class/typec/port0/data_role
```

### With the newer kernel

`mrtest` installs the packages that Nura's own servers built for a request. It is not reviewed yet, so first make sure that you can repeat step 1.

```bash
sudo apk add mrtest
mrtest add 10190
sudo reboot
```

Then repeat this whole section. If the phone does not start, install the image again.

## 3. The kernel

```bash
zcat /proc/config.gz > config-"$(uname -r)"
```

Copy that file to the PC and compare it with what the tool needs:

```bash
kernel/oneplus6/check-config config-7.3.7-sdm845
```

It should list as missing CAN, `gs_usb`, the CH341, PL2303 and MaxLinear cables and the infrared interface. `op6-402` adds them.

**Do not scan the internal I2C buses**, not even to look: `i2cdetect` can damage the power chip.

## 4. Bluetooth

```bash
bluetoothctl show
bluetoothctl --timeout 20 scan on
```

Devices nearby must appear. If there is no controller, look at `sudo dmesg | grep -i -E 'bluetooth|qca'`.

## 5. NFC

```bash
ls /sys/class/nfc
sudo apk add neard
sudo nfctool --device nfc0 --enable --poll
```

Bring one of your own tags to the back, slowly. Nura's wiki says that it works. **If no tag appears, `op6-406` is not done**, and version 0.1 does not wait for it.

## Results

| Question | Result |
|---|---|
| Date, model and version of Nura | |
| Kernel, original and newer | |
| Hub 1: maker and model; data role; voltage | |
| Hub 2: maker and model; data role; voltage | |
| Does the MCP2221 appear, and its serial port? | |
| Five reconnections without errors? | |
| Options that `check-config` says are missing | |
| Bluetooth: how many devices | |
| NFC: which tag | |

| If | Then |
|---|---|
| A hub works with either kernel | The phone stage continues, and that hub is written in the roadmap |
| No hub works | The phone stage stops, and the PC version continues |
| Only Bluetooth or NFC fail | The stage continues, and the function is left out |
