<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Guide somebody remotely

Somebody is next to the equipment, and you are not. You can see what they capture, live. **You cannot operate anything**, only talk to them.

## Who is next to the equipment

1. Turn it on, once. It is off in a new installation: put `net_api = true` in `/etc/interpres/flags.toml`, and restart the service.
2. Be in the same network as the other person. If you are somewhere else, start a tunnel first, such as WireGuard.
3. Share the interface of that network. In Glossa, **Remote access** and **Share…**. In the terminal:

   ```bash
   interpres-cli remote share --on wlan0
   ```

4. Send the code in a private message. **Whoever has it sees everything of the session**, which can include passwords.
5. Work as always. Ctrl+C, or **Stop sharing**, cuts it at once.

![Remote access in Glossa](../images/sessions-remote-1200.png)

## Who looks

In Glossa, **Remote access** and **Look at another computer**. In the terminal, each command asks for the code:

```bash
interpres-cli remote look
interpres-cli remote follow candlelight-0001/can0 --j1939
interpres-cli remote records --only problems
```

You need no adapter, and Interpres does not have to be running in your computer.

## Is it safe

- Everything is encrypted, and the code also says which computer is the right one.
- The code ends after 8 hours, and is for one computer at a time.
- The service has no order to operate the equipment from the network.
- If it says that **it is not the computer of the code**, stop, and ask for another code by another way.

More in [Remote access](../remote-access.md).
