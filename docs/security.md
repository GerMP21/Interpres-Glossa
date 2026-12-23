<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: GPL-3.0-or-later
-->

# Permissions and writes

## Who can do what

[polkit](https://github.com/polkit-org/polkit), the system's permission service, decides. The rules are in `/usr/share/polkit-1/actions/eco.interpres.policy`.

| Action | Someone at the computer | Over SSH |
|---|---|---|
| `eco.interpres.read`: take a bus to scan or read, and control sessions | Allowed | Asks for the user's password, and remembers it for a few minutes |
| `eco.interpres.modbus-read`: send [Modbus requests that read](protocols/modbus.md#read) | Asks for the user's password, every time a port is prepared | The same |
| `eco.interpres.write`: change a circuit | Asks for the user's password | Asks for the user's password |

**A write is confirmed once for each program and [session](sessions.md).** Closing the program or the session ends the permission. Every `interpres-cli` command is a new program, so each one asks.

An administrator can change this with a rule in `/etc/polkit-1/rules.d`.

## Who asks for the password

An *agent*: a small program that shows polkit's question.

- **Terminal and SSH:** `interpres-cli` starts a text agent (`pkttyagent`) by itself.
- **GNOME and KDE:** they include a graphical one.
- **niri and other window managers:** install one, such as `polkit-gnome`, and start it with the session. In `~/.config/niri/config.kdl`:

```
spawn-at-startup "/usr/lib/polkit-gnome/polkit-gnome-authentication-agent-1"
```

Without an agent, writes fail with `permission_denied` and nothing is sent.

## What every write needs

1. **The bus**, which only one program can have.
2. **The voltage of the circuit**, 3.3 V or 5 V, or RS-232 or RS-485 levels on a serial port. If the bridge can measure it and it is more than 10 % away, Interpres warns. No bridge measures it yet, so check it with a multimeter.
3. **A confirmation**, as above. Addresses that usually belong to memories need another one.
4. **Its record.** The write is stored on the disk before it happens. If that fails, nothing is sent.

These rules are in the daemon, so they apply to every program.

## Privileges of the daemon

It runs as the `interpres` user and never as root. Its only capability is `CAP_NET_ADMIN`, which it needs to put a CAN adapter in listen-only mode. It reaches USB bridges only through its udev rules. Ports that are only for listening are opened without permission to write, and nothing in the program can send on CAN.

## The write log

Each session has an `escrituras.log` with one line per write and its result. See [its format](sessions.md#escrituraslog). The API has no way to change or delete it. The files belong to the `interpres` user, so only an administrator can.
