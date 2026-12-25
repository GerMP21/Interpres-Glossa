<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# UDP and TCP

Receives what a board or a machine sends over the network, and sends test messages to it. Everything is shown and recorded as it arrives: Interpres does not guess the protocol.

## Listen

```console
$ interpres-cli net udp listen 5005 --on lo --seconds 2
127.0.0.1:40001     12  temp=21.5 C\n
127.0.0.1:40001      2  \x01\xff
```

Each line has the source, the number of bytes and the content. Bytes that are not text are shown as `\x01`; `--hex` shows all of them as bytes. **In UDP, each line is one datagram**, whole and in the order in which it arrived.

`net tcp listen PORT` waits for devices that connect to this computer, up to 16 at the same time:

```text
192.168.1.40:51514  connected
192.168.1.40:51514     12  temp=21.5 C\n
192.168.1.40:51514  closed the connection
```

**In TCP, a line is not a message.** The network can join two messages or divide one. Use what the protocol of the device says to separate them. A connection that fails says `connection failed` and the reason, which is not the same as one that the device closed.

- **The command says at which addresses it can be reached.** Without `--on` it uses all of the addresses of this computer, so any network can send to it. `--on wlan0` or `--on 192.168.1.20` uses only one.
- The port closes when the command ends.
- **Ports below 1024 are not available**, because Interpres has no privileges to open them. For Modbus TCP or a web port, configure another one in the device, such as 5020.

If nothing arrives, check the address and the port in the device. Then check the firewall of this computer: many systems block what arrives, and Interpres does not change that.

## Send

```console
$ interpres-cli net udp send 127.0.0.1:5006 status --seconds 1
127.0.0.1:5006      2  ok
```

Sending changes something outside this computer, so it asks for a [confirmation](../security.md) and is recorded first. It needs no voltage. It goes only to the address that you write, once, and is never repeated.

- `--bytes "02 31 03"` sends bytes, and `--ending lf` adds the end of a line.
- After it, the answers that arrive in one second are shown, or in `--seconds`.
- **Sent does not mean received.** UDP never says it. If nothing arrives, no response was observed: that does not prove that the device is off.
- Some devices only answer to a fixed port of this computer: `--from-port 5005`.
- `255.255.255.255` sends to every device of the network, as many boards ask for to be found.

`net tcp send` connects, sends once and shows the answer. `net tcp connect` only connects and shows what the device says, which is useful with those that greet:

```console
$ interpres-cli net tcp connect 127.0.0.1:5007 --seconds 1
127.0.0.1:5007  connected
127.0.0.1:5007     14  READY v1.4.2\r\n
127.0.0.1:5007  closed the connection
```

A name such as `esp32.local:80` also works. The command says which address it found, and the session records that address.

## When messages are lost

A device can send faster than this computer attends to it. Linux discards datagrams then, and Interpres shows and records how many. It only knows it when the next one arrives. TCP does not lose bytes: it makes the device wait.
