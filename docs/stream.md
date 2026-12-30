<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Live data

D-Bus cannot carry thousands of messages per second. While a bus is being captured, `Subscribe` of the `eco.interpres.Stream` interface returns a Unix socket (`SOCK_SEQPACKET`) with what arrives. Rust programs can use `Client::subscribe`.

- Any number of programs, up to 16 per bus, can watch the same capture. Only the one that acquired the bus controls it.
- The socket is only for reading. Closing it ends the subscription.
- **A program that reads slowly loses the oldest records and is told how many.** Each one has 4 MiB of queue in the daemon. It never delays the capture, the session or other programs.
- The session is recorded separately, so what a program loses is still in the session.

## Format

Each packet has one or more complete records, up to 128 KiB in total. Numbers are little-endian.

| Field | Size |
|---|---|
| Type | 4 bytes |
| Length of the content | 4 bytes |
| Content | The length above |

| Type | Name | Content |
|---|---|---|
| 1 | Hello | `IPRS`, major version (2), minor version (2), kind of data (4), bus as UTF-8 |
| 2 | Data | Sequence number (8), nanoseconds since 1970 (8), data |
| 3 | Loss | Records that this program lost (8), records that the daemon lost (8), whether the daemon also lost an unknown amount (1) |
| 4 | End | Reason as UTF-8. Nothing follows. |
| 5 | Errors | Reception errors of a serial port since it was opened: framing, parity, breaks and overruns (8 each). Some bytes before it are wrong. |

| Kind of data | Meaning |
|---|---|
| 1 | Bytes as they arrived. A record is not a message: it can hold a part of one or several. |
| 2 | One CAN frame per record: its identifier (4), its length (1) and its data (0 to 8). In the identifier, bit 31 means extended, bit 30 a remote request, which has no data, and bit 29 a report of an error, as in `linux/can.h`. |
| 3 | One complete message per record, such as a notification of a BLE device. It can be empty. |
| 4 | What happens in a [network port](protocols/network.md): event (1), length of the source (1), address and port of the other end as UTF-8, and data. Events: 0, a TCP connection opened; 1, data arrived: a whole UDP datagram, or a block of TCP, which is not a message; 2, the other end closed the connection; 3, it failed, and the data is the reason. |
| 5 | One [spectrum sweep](protocols/radio.md) per record: its number (4), and then each of its parts: frequency of the first level in hertz (8), distance between two levels in hertz as a double (8), measurements of each level (4), how many levels (4), and the levels in relative decibels as floats (4 each). The parts end with the record. |
| 6 | One message of a [radio sensor](protocols/radio.md#sensors) per record, as a JSON object: `level_db`, and `sensor`, which is `null` for what is not a sensor. A sensor has `key` (`model`, `id` and `channel`, empty if it sends none), `values` (`name`, `value` and `unit`), `battery` from 0 to 1 or `null`, `check` or `null` if nothing proves the content, and `saved`. |
| 7 | One [edge of a GPIO line](protocols/gpio.md#watch-every-edge) per record: what happened (1), line (4) and what was lost before it (8). What happened: 0, it went from high to low; 1, from low to high; 2, the bridge had no room for some edges, and then the line is 0 and the last field says how many times. The time of the record is when it reached the computer. |
| 8 | One message of a [LoRa board](protocols/lora.md) per record, as a JSON object. `board` has its settings if they changed, or `null`. `reading` has what a node measured, or `null`: `node`, `name` (empty if it gave none), `own`, whether it is the board itself, `values` (`name`, `value` and `unit`), `level_dbm`, `over_noise_db`, `hops` and `board_time` (seconds since 1970), which are `null` if they are not known, `through_internet`, and `saved`. With both `null` it is other traffic of the mesh, and nothing else is said of it. |

- The first record is always Hello. **Close the stream if you do not know its major version.**
- Skip types that you do not know, and ignore bytes after the fields that you do: a minor version can add them.
- Loss has totals since you subscribed (for this program) and since the capture started (for the daemon). It comes before the first record after the gap. The sequence numbers skip what this program lost.

## Example

This script decodes a packet without using any code of Interpres:

```python
import struct, sys

packet = bytes.fromhex(sys.argv[1])
while packet:
    kind, length = struct.unpack_from("<II", packet)
    content, packet = packet[8:8 + length], packet[8 + length:]
    if kind == 1:
        magic, major, minor, data = struct.unpack_from("<4sHHI", content)
        print("hello", magic.decode(), f"{major}.{minor}", data, content[12:].decode())
    elif kind == 2:
        print("data", *struct.unpack_from("<QQ", content), content[16:].hex())
    elif kind == 3:
        print("loss", *struct.unpack_from("<QQ?", content))
    elif kind == 4:
        print("end", content.decode())
    elif kind == 5:
        print("errors", *struct.unpack_from("<QQQQ", content))
```

With this packet:

```text
010000001800000049505253010000000200000063616e2d303030312f63616e02000000130000000700000000000000150d160b64de83180001ff03000000110000000c0000000000000003000000000000000105000000200000000400000000000000030000000000000002000000000000000100000000000000040000000700000073746f70706564
```

It prints:

```text
hello IPRS 1.0 2 can-0001/can
data 7 1766500000123456789 0001ff
loss 12 3 True
errors 4 3 2 1
end stopped
```
