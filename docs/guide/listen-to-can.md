<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Listen to CAN

> **Read [Safety with machinery](../safety.md) first.** You need the owner's authorization in writing, and an adapter with galvanic isolation. No adapter has been accepted by this project yet.

Interpres cannot send anything on CAN. It listens without even acknowledging.

## Turn it on

It is off in a new installation. Put `can_listen = true` in `/etc/interpres/flags.toml`, and restart the service:

```bash
sudo systemctl restart interpres
```

## Connect

1. Turn the machine off. Leave the 120 Ω termination of your adapter disconnected.
2. Join CAN H, CAN L and the ground of the bus side.
3. Work with the battery of the laptop, without its charger.

## With Glossa

Open **CAN, J1939, ISOBUS**, choose the speed and press **Listen**. The top has to say **Listen-only, confirmed**.

![CAN traffic in Glossa](../images/sessions-can-traffic-1200.png)

## With the terminal

```bash
interpres-cli can monitor candlelight-0001/can0 --bitrate 250000
interpres-cli can stats candlelight-0001/can0 --bitrate 250000 --seconds 10
```

The first one shows each frame. The second one, how often each identifier appears, which is how you see that a module went silent.

## If you see

| | It is usually |
|---|---|
| Only errors | Another speed. Try 500000. A wrong one does not disturb the bus. |
| Nothing | The machine is off, or that connector has no CAN. In many cars there is a gateway in the middle. |
| That the adapter is refused | Its firmware does not confirm listen-only mode. It cannot be used. |

**If the machine behaves in another way, disconnect at once.**

To read faults with their names, continue with [See the faults of a machine](see-machine-faults.md). More in [CAN](../protocols/can.md).
