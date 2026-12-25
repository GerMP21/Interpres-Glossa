<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Remote access

Someone in another computer can look at what this one captures, for example to guide a technician. **They can look and nothing else:** the technician keeps the equipment in their hands. It is off until somebody turns it on.

## Turn it on

Whoever manages the computer adds this line to `/etc/interpres/flags.toml` and restarts the service:

```toml
net_api = true
```

```bash
sudo systemctl restart interpres
```

This only permits it. Nothing listens on the network until somebody shares.

## For the technician

1. Join the network where the other person is. If they are somewhere else, start a tunnel first, such as WireGuard: its interface is the one to share.
2. Share that interface. `ip -brief address` says its name.

```bash
interpres-cli remote share --on wlan0
```

3. Send the code that appears only to the person who will look, in a private message. It starts with `interpres://`. `--qr` also shows it as a QR.
4. Work as always. The terminal says who is looking and since when.
5. Press **Ctrl+C** to stop. It closes every connection at once.

The code is valid for 8 hours, for one computer at a time. `--minutes 30` changes it, up to one day. Another person needs another code: `interpres-cli remote invite`, from another terminal.

If the firewall of the computer blocks it, permit the TCP port 47373 in that network, or choose another with `--port`. Interpres does not change the firewall.

By default the session that is active meanwhile is shown. `--session 20261224-101500` shows only that one.

From any other terminal of the technician:

| Command | What it does |
|---|---|
| `interpres-cli remote status` | Says whether the computer is shared, with whom, and how many connections were refused |
| `interpres-cli remote revoke 1` | Makes the code 1 useless and closes its connection |
| `interpres-cli remote stop` | Stops sharing, whichever program started it |

## For the person who looks

Interpres does not have to be running in your computer. Run one of these and paste the code when it asks:

| Command | What it shows |
|---|---|
| `interpres-cli remote look` | The other computer: bridges, buses, session, and what is being listened to |
| `interpres-cli remote follow BUS` | What arrives on a bus, live. `--j1939` decodes it, and `--hex` shows bytes |
| `interpres-cli remote records` | Every operation of the session, with its result. `--only problems` leaves the failures |

Do not write the code in the command: other users of your computer can see the arguments of a program. For scripts there is the variable `INTERPRES_REMOTE`.

If the connection drops, it is tried again until the code expires. When it returns you see from when to when it was missing, and how many records you did not receive. The session of the other computer has them all.

## What can go wrong

| Message | What it means |
|---|---|
| The other computer did not answer | It is not sharing, you are on another network, or a firewall blocks it |
| It is not the computer of the code | **Stop.** Another computer answered at that address. Nothing was sent to it. Ask for a new code by another way. |
| The code expired, was revoked or never was of that computer | Ask for a new one |
| Another computer is using this code | Ask whether somebody else should be looking. If not, the technician must revoke it. |

## Threats

| Threat | Protection |
|---|---|
| Somebody operates the equipment from outside | The server only has an object to look, with four methods. Writes, Modbus reads, scans, taking a bus, settings and exports do not exist there. A test tries every method of the daemon. |
| Somebody without the code looks | Every connection needs a random token of 256 bits. Without it the answer is empty, and does not say what this computer is. After five wrong ones in a minute, that address is not heard. |
| The network is spied on, or somebody pretends to be the technician | Everything travels with TLS 1.3. The code has the SHA-256 of the certificate, which is new each time and exists only in memory. |
| The code is published by mistake | It ends by itself, only one computer can use it, the technician sees its address, and can revoke it. |
| Somebody connects from the Internet | Interpres listens only on the chosen interface, and refuses addresses that are not of its network. A tunnel to a single address, like those of Tailscale, has no such network: everybody who can use the tunnel can try a code. |
| The code stays in a log or on the disk | The daemon keeps only its hash, in memory. The code is never recorded. |
| A slow connection delays a capture | Each connection has its own queue. What does not fit is discarded only for that viewer, and counted. |

It does not protect from who has the code. **They see everything of the session**, which can include passwords and data of the client, so ask the client first.

This cryptography does not resist a future quantum computer that decrypts what somebody recorded today.

## The protocol

JSON-RPC 2.0 over a WebSocket with TLS, at `wss://ADDRESS:PORT/`, with the header `Authorization: Bearer TOKEN`. The code is `interpres://TOKEN@ADDRESS:PORT/FINGERPRINT`, with the token and the fingerprint in hexadecimal.

| Method | Parameters | Result |
|---|---|---|
| `get_state` | None | `version`, `program_version`, `computer`, `bridges`, `status`, `session` or `null`, and `captures` with `bus`, `kind` and `capture` |
| `get_records` | `session`, `after`, `count` and `filter`: `all`, `writes` or `problems` | Up to 500 lines of [`transacciones.jsonl`](session-format/README.md) that follow a number. Only of a session that is shown. |
| `subscribe` | `bus` | `subscription`, `capture`, and `sequence` of the next record |
| `unsubscribe` | `subscription` | Whether there was one |

- The notification `state` has the result of `get_state`, each time that it changes.
- Each binary message starts with the number of its subscription, of 32 bits with the least significant byte first. The rest is a packet of [live data](stream.md).
- `capture` is different for each capture. After an interruption, if it is the same one, the difference between numbers says how much was lost.
- An error of Interpres has the code -32000, and `data` with `code`, `bus`, `action` and `errno`.
- The server closes a connection that says nothing in 30 seconds. A ping is enough.
- A connection that ends on purpose, because of its code or because nothing is shared any more, is closed with the reason 4001. The program must not try again.
- The major part of `version` changes when older programs would stop working.
