<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Modbus

Over a serial line it is called Modbus RTU. Over the network it is Modbus TCP, which [is read in another way](#read-over-the-network).

**On a serial line, always listen first.** An RS-485 network has one master that asks and devices that answer. If two masters speak at once, their messages collide, and a pump or an inverter can stop. Listening tells you who is there, at what speed and which registers they use, without any of that.

Read [Safety with machinery](../safety.md) before connecting to equipment in service, and get the written authorization of its owner.

## Connect

- Use an RS-485 adapter that changes the direction by itself. Connect A to A, B to B, and GND if the equipment has it. Manufacturers do not agree on which wire is A: if only invalid bytes appear, exchange them.
- On industrial equipment, use an adapter with galvanic isolation.
- Leave the 120 Ω termination of the adapter disconnected. The network already has its own.

An adapter could drive the line when it is opened or powered. Interpres cannot detect that, so each model must be checked before it is used on equipment in service.

## Listen

Modbus is off in a new installation. Set `modbus_read = true` in `/etc/interpres/flags.toml` and restart the service.

```console
$ interpres-cli modbus sniff ftdi-A50285BI/uart0 --baud 9600 --seconds 60
    0.000000  device 5    asked: read holding registers 100 to 101
    0.031022  device 5    100 to 101 = 250 65436
    1.000317  device 6    asked: read coils 0 to 2
    1.024101  device 6    refused to read coils: it does not have this address (exception 2)
    2.000544  device 7    asked: read input registers 0
    2.000544  device 7    no response observed to: read input registers 0

5 frames, 0 groups of bytes without a valid frame, 1 requests with no response observed
```

**Nothing is sent.** Interpres opens the port without permission to write, so not even a mistake in the program could send something.

- You need the speed and the format. Many devices use 9600 or 19200 with 8N1 or 8E1: `--format 8E1`. [`uart detect`](uart.md#find-the-speed) can propose a speed.
- **Registers have the number that travels on the network**, from 0. Many manuals add 1, or write 40101 for holding register 100.
- Values are shown as they arrive, from 0 to 65535. Some manuals say that a register is signed or has a scale: here, 65436 would be -100.
- With an adapter that does not count reception errors, the end says so: bytes can have arrived wrong without notice. [Only the FTDI cables](uart.md#reception-errors) are known to count them. With `--json`, `reception_errors` is then `null`.
- **No response observed** appears after 1 second, or `--wait`, or when the master asks for something else. The device can be off, or the response can have been lost.

## Read

**Reading transmits.** Listening only shows what a master asks. To ask yourself, Interpres sends requests, so the network must not have another master.

```console
$ interpres-cli modbus read ftdi-A50285BI/uart0 holding 100 2 --baud 9600 --device 5 --voltage rs485
100 to 101 = 250 65436
```

You can read `coils`, `discrete` inputs, `holding` registers and `input` registers. **Interpres cannot write with Modbus:** the code to build such a request does not exist.

What happens, always in this order:

1. **It listens for 10 seconds without permission to write.** A single byte stops everything: a master at another speed looks like noise. `--listen 60` listens for longer, and nothing makes it shorter.
2. **It asks for your password.** Silence does not prove that you are alone. A PLC can ask every few minutes, or be off. Look for one before you accept.
3. **It sends each request once.** It never repeats one, because more traffic does not help a network with problems.
4. **It stops if something else speaks**, also between requests. The port is closed, and reading again starts from the first step.

- **Some devices change when they are read**: counters that return to 0, or alarms that are cleared. Check the manual first.
- `--voltage rs485` declares the level of the lines, as for [any other write](../security.md#what-every-write-needs).
- Every request is in the [session](../sessions.md), and in its `escrituras.log` as `modbus.read`.

| Error | Meaning |
|---|---|
| `no_response` | Nobody answered in 1 second, or `--wait`. The next request waits for the same time again, so that a late answer cannot pass for another one. |
| `bus_failure` | The device refused, or the answer was corrupt, incomplete or of another device. No value is shown. |
| `busy` | Something else spoke |

### With names and units

A file can say what each register means. Copy [the example](modbus-example.toml) and write the registers of your device, from its manual:

```console
$ interpres-cli modbus read ftdi-A50285BI/uart0 --map inverter.toml --baud 9600 --device 5 --voltage rs485
Running                       on
Battery voltage               230.0 V
Energy                        131.073 kWh
Temperature                   -10.0 °C
```

- Interpres joins neighboring registers in one request, and never reads one that is not in the file.
- Numbers of 32 bits use two registers, and manufacturers do not agree on which one goes first. `order` is required, because the wrong one gives values that look possible.

## Read over the network

Many PLCs, meters and inverters answer over Ethernet or WiFi. No adapter is needed, only the address of the device, and the written authorization of its owner.

```console
$ interpres-cli modbus tcp read 192.168.1.50 holding 100 2
100 to 101 = 2300 65436
```

**Reading transmits, and here nothing can be listened to first.** Two masters do not collide on a network, but Interpres cannot know who else uses the device. Ask the person in charge:

- **How many connections it accepts.** Some devices accept one or two, and ours could take the place of the control system.
- **Whether a gateway is in the middle.** `--unit` chooses the device behind it, from 0 to 247. The gateway passes the requests to a serial line that can have another master. Without `--unit` it is 255, for a device that is directly on the network.

What happens:

1. **It asks for your password** for that address, port and unit. Before that it only looks up the name, if you wrote one.
2. **It opens one connection** and sends one request at a time, at least 100 ms apart. Only functions 01 to 04 exist, as on a serial line.
3. **It sends each request once.** After any failure it closes the connection, so that a late answer cannot pass for another one. If the device refuses, it did answer: Glossa keeps the connection, and the command ends.

- `--every 5` repeats the reading every 5 seconds, until Ctrl+C or the first failure. The shortest is 1 second.
- `--map` works [as on a serial line](#with-names-and-units), and `--wait` gives a slow device more time, up to 30 seconds.
- The port is 502. Write another one as `192.168.1.50:1502`.
- **Nothing proves who answered.** Modbus TCP has no identity and no protection: anybody in that network can read, change or invent an answer.
- Interpres does not look for devices, addresses or units. You must know them.
- Some cheap gateways send RTU frames inside TCP. Interpres does not read them, and says that what answered is not Modbus TCP.

| Error | Meaning |
|---|---|
| `no_response` | Nobody answered in 1 second, or `--wait`. The unit can be wrong. |
| `disconnected` | The connection was closed, or the answer was cut or not valid. No value is shown. |
| `bus_failure` | The device refused, with the number and the meaning of its exception |
| `busy` | Another program of this computer reads from that device through Interpres |

## What is not certain

| It says | Meaning |
|---|---|
| `invalid` | Bytes that do not form a frame with a correct CRC. Registers are never read from them. If nothing else appears, the speed, the format or the polarity is wrong. |
| `ambiguous` | The CRC is correct, but the frame can be a request or a response, usually because the capture started midway. Its function can also be unknown. |
| `the request was not heard` | A response without its request, so nobody knows which registers it has |

USB adapters join bytes and lose the silences that separate the frames. Interpres separates them by their structure and their CRC, so the times are only approximate.

## Recordings

The [session](../sessions.md) stores every byte. Read it again without the hardware or the daemon:

```console
$ interpres-cli modbus sniff --file ~/session/transacciones.jsonl
```
