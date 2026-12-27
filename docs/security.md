<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Permissions and writes

## Who can do what

[polkit](https://github.com/polkit-org/polkit), the system's permission service, decides. The rules are in `/usr/share/polkit-1/actions/eco.interpres.policy`.

| Action | Someone at the computer | Over SSH |
|---|---|---|
| `eco.interpres.read`: take a bus to scan or read, use [Bluetooth](protocols/ble.md), look for [WiFi networks](protocols/wifi.md), open [network ports](protocols/network.md), control sessions, and [share this computer](remote-access.md) | Allowed | Asks for the user's password, and remembers it for a few minutes |
| `eco.interpres.modbus-read`: send [Modbus requests that read](protocols/modbus.md#read) | Asks for the user's password, every time a port is prepared | The same |
| `eco.interpres.modbus-tcp-read`: read [a Modbus device over the network](protocols/modbus.md#read-over-the-network) | Asks for the user's password, for each address, port and unit, every time it connects | The same |
| `eco.interpres.write`: change a circuit, or send network messages | Asks for the user's password | Asks for the user's password |

**A write is confirmed once for each program and [session](sessions.md).** Closing the program or the session ends the permission. Every `interpres-cli` command is a new program, so each one asks.

An administrator can change this with a rule in `/etc/polkit-1/rules.d`.

## Who asks for the password

An *agent*: a small program that shows polkit's question.

- **Terminal and SSH:** `interpres-cli` starts a text agent (`pkttyagent`) by itself. polkit only asks somebody who logged in, so it does not work from a service or a scheduled task.
- **GNOME and KDE:** they include a graphical one.
- **niri and other window managers:** install one, such as `polkit-gnome`, and start it with the session. In `~/.config/niri/config.kdl`:

```
spawn-at-startup "/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1"
```

Without an agent, writes fail with `permission_denied` and nothing is sent.

## What every write needs

1. **The bus**, which only one program can have.
2. **The voltage of the circuit**, except for network messages: 3.3 V or 5 V, or RS-232 or RS-485 levels on a serial port. If the bridge can measure it and it is more than 10 % away, Interpres warns. No bridge measures it yet, so check it with a multimeter.
3. **A confirmation**, as above. Addresses that usually belong to memories need another one.
4. **Its record.** The write is stored on the disk before it happens. If that fails, nothing is sent.

These rules are in the daemon, so they apply to every program.

## Privileges of the daemon

It runs as the `interpres` user and never as root. Its only capability is `CAP_NET_ADMIN`, which it needs to put a CAN adapter in listen-only mode. It reaches USB bridges only through its udev rules. Ports that are only for listening are opened without permission to write, and nothing in the program can send on CAN. It asks BlueZ, the Bluetooth service of the system, to scan and read, and has no way to write to a device, pair, or turn the radio on. It asks NetworkManager for WiFi scans: `50-interpres.rules` permits only that, since a service without a session would need an administrator for each one.

systemd also gives it a read-only system, no access to the homes of users, its own temporary directory and only the system calls that a service needs. It can write only in `/var/lib/interpres`. The unit says which limits are left out, and why.

**With OpenRC there are fewer barriers.** The user, the only capability, the permissions of the files and the ban on gaining privileges are the same. OpenRC has no equivalent of the rest: the daemon sees the whole system, as any other program of its user, and its system calls are not limited.

## The reader of Bluetooth traffic

[Recording the traffic of a device](protocols/ble.md#record-the-traffic-of-a-device) is off by default. The kernel only gives that traffic to a program with `CAP_NET_RAW`, and gives all of it: also what a keyboard sends. The daemon does not have that capability. Another program does:

- systemd starts `interpres-ble-capture` for each capture, with its own user, only that capability, no network and no access to files. Only the `interpres` user can open its socket. It refuses to run as root.
- With OpenRC it cannot start for each capture, so its service waits all the time, and has to be started apart. It listens to nothing until the daemon asks, and serves one capture after another. It has the same user, capability and socket permissions, but not the limits on the network and the files.
- It accepts two orders: start with one address, and stop. It ends by itself after an hour at most, or if the daemon leaves.
- It gives the daemon only what is certain to belong to the chosen device. A list says which messages can be saved, and one that is not there is counted and forgotten. **Pairing messages and the orders with keys are never on it**, so they reach neither the daemon nor the disk.
- It cannot send anything through that channel.

`tests/docker/check-capabilities` checks that each process has only its own capability.

## Network ports

Interpres has none open until a program asks for one, and closes it when that program ends. The answer says at which addresses it can be reached, and anyone in those networks can send to it. What arrives is only shown and recorded. Interpres does not change the firewall.

## Remote access

With the flag `net_api`, which is off by default, a program can [show this computer](remote-access.md) to another one of the same network. It needs a code, everything is encrypted, and there is nothing to operate the equipment with. It needs the `eco.interpres.read` permission, since whoever has it can already read and export the same.

## The write log

Each session has an `escrituras.log` with one line per write and its result. See [its format](sessions.md#the-files-of-a-session). The API has no way to change or delete it. The files belong to the `interpres` user, so only an administrator can.
