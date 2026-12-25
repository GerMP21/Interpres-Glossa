<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Bluetooth Low Energy

Interpres looks for nearby sensors and stations, lists what they offer, reads their values and receives their notifications. It uses BlueZ, the Bluetooth service of Linux. **It cannot write to a device:** that code does not exist.

## The radio

Interpres never turns the radio on. If it cannot be used, each command says why and what to do: it is off, airplane mode blocks it, the computer has none, or BlueZ is not running.

## Look for devices

```console
$ interpres-cli ble scan --seconds 2
Address             Signal  Name
C4:11:22:33:44:55  -61 dBm  Station  [Battery]
D0:00:00:00:00:01  -88 dBm  (no name)  [Battery]
```

- **The signal** is in dBm: -50 is very close, and -90 is almost out of reach. It is not a distance.
- **A device that is not in the list** can be asleep, or connected to a phone. Many stop announcing themselves while they are connected.
- **Addresses can change.** Phones and many sensors use random ones, so two addresses can be the same device. `--json` says which ones are `random`.
- The session records the addresses and names of all the devices heard, also those of other people. Consider it before you share one.

## See what a device offers

```console
$ interpres-cli ble inspect C4:11:22:33:44:55
180f  Battery
  0x000b  2a19  Battery Level  [read, notify]
181a  Environmental Sensing
  0x0011  2a6e  Temperature  [notify]
  0x0014  2a6f  Humidity  [read, write]
  0x0016  2a00  Device Name  [read, indicate]
```

Each characteristic has a handle, a UUID, a name if it is a standard one, and what the device permits. `write` can appear there, but Interpres does not use it.

If the device was not heard recently, the command looks for it for up to 15 seconds. Each device has one client at a time. If another program had connected it, that connection stays when Interpres finishes.

## Read a value

```console
$ interpres-cli ble read C4:11:22:33:44:55 2a19
57
```

Use the UUID, or the handle with `0x` if the UUID is repeated. Values are shown as bytes, as they arrive. The manual of the device, or the specification of the characteristic, says what they mean. Here, 0x57 is 87 %.

Some devices only answer if they are paired. Interpres does not pair: do it in the settings of the system.

## Receive notifications

```console
$ interpres-cli ble watch C4:11:22:33:44:55 2a6e --seconds 1
     0.000  c4 09
```

**This changes something in the device.** To receive notifications, BlueZ writes the descriptor that turns them on, and turns them off at the end. The session records it before it happens. No other value is written.

- The time counts from the first notification, with the clock of the computer when it arrived.
- Each line is one notification, also if it repeats the last one.
- If the device leaves, the command ends with an error. What arrived is in the session.
- If another program is already subscribed to the same characteristic, BlueZ can refuse. Close that program.

## Record the traffic of a device

When a device disconnects or answers badly, its values do not say why. The traffic between it and this computer does. Whoever manages the computer has to turn it on, in `/etc/interpres/flags.toml`:

```toml
ble_capture = true
```

It also needs its own service: `sudo systemctl enable --now interpres-ble-capture.socket`. Then restart Interpres.

1. **Ask whoever owns the device.** The file has its names, values and messages, except what the pairing protects.
2. Disconnect the device from this computer. A connection that already exists cannot be recognized, so what it carries is left out.
3. Start the capture:

   ```console
   $ interpres-cli ble capture C4:11:22:33:44:55 --seconds 60
   ```

4. When it says **Capturing**, use the device from another terminal, for example with `ble read` or `ble watch`. Announcements only arrive while something is scanning.
5. It ends with the time, up to one hour, or with Ctrl+C. The file is `trafico-1.btsnoop`, in the [session](../sessions.md). `btmon -r FILE` and Wireshark open it.

At the end it says how many packets it left out, and why:

| Left out | Reason |
|---|---|
| Of other devices or unknown | The kernel gives the traffic of every Bluetooth device, such as a keyboard or headphones. Only what is certain to be of the chosen one is saved. |
| That can have keys | Those of a pairing, and the orders that turn on the encryption |
| Lost | They arrived faster than the computer read them. The capture has holes. |

- **It is not a radio analyzer.** It has what this computer sent and received. It cannot hear two other devices that talk to each other.
- The messages of a paired device are saved as the computer sees them, without encryption.
- There is one capture at a time. If the file reaches 256 MiB, it ends.
