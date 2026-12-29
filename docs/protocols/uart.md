<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Serial ports: UART and RS-232

A serial port has no addresses and no clock. Both sides must use the same speed and format, which you must know beforehand.

## TTL and RS-232 are not the same

| | Idle line | Range | Where |
|---|---|---|---|
| TTL (3.3 V or 5 V) | High, near the supply | 0 V to the supply | Pins of a board, an MCP2221 or most small USB adapters |
| RS-232 | Negative | -15 V to +15 V, and inverted | DB9 connectors on scales, PLCs and industrial equipment |

**Connecting an RS-232 line to a TTL adapter can destroy the adapter and the board.** Interpres cannot detect which one you have, because both look the same through USB. Before connecting, measure the idle line against GND with a multimeter: a negative voltage means RS-232.

Connect GND to GND, the TX of one side to the RX of the other, and do not connect the supply. To only listen, leave the adapter's TX disconnected.

## Listen

```console
$ interpres-cli uart monitor mcp2221-0001/uart0 --baud 9600 --seconds 1
ST,+00012.5 kg
```

- **Nothing is sent, and no confirmation is needed.** Without `--seconds`, it continues until Ctrl+C.
- `--format 7E1` changes the data bits, the parity (N, E or O) and the stop bits. It is 8N1 if you say nothing.
- `--hex` shows the bytes, with the seconds since the first one.
- Bytes that are not text appear like `\x1b`, so a device cannot control your terminal. The session keeps the original bytes.

If the text makes no sense, the speed is probably wrong.

## Find the speed

```bash
interpres-cli uart detect mcp2221-0001/uart0
```

This listens at the usual speeds, half a second each, until one stands out or 20 seconds pass. **It sends nothing**, so the device must be sending. If it only does so when it starts, restart it during the search.

Interpres orders the speeds by how much readable text, how many framing errors and how much repetition there was, and shows this evidence. **The result is a proposal, not a measurement:** check with `uart monitor` that what arrives makes sense. The confidence only orders the candidates; it is not a probability.

- It also proposes 7E1 or 7O1 if every byte has that parity.
- It says that it could not decide when the evidence is not enough. This is usual with binary protocols, above all with a bridge that is not known to count framing errors. **Only the ones of FTDI and the [Pico](../pico.md) are.**
- An unusual speed is not found unless you add it: `--speeds 9600,31250`. To measure one, use a logic analyzer.

The port is opened only once, because opening it can restart some [boards](#dtr-and-rts).

## Send

```console
$ interpres-cli uart send mcp2221-0001/uart0 version --baud 115200 --ending cr --voltage 3.3
U-Boot 2024.01
```

- `--voltage` declares what you measured: `3.3`, `5`, `rs232` or `rs485`. Interpres does not send without it.
- The system asks for a [confirmation](../security.md) first.
- Many devices need `--ending cr` or `--ending crlf` to accept a command.
- `--bytes` sends bytes, such as `"02 31 03"`.
- It shows what arrives for one more second, or for `--seconds`.

If the transmission does not finish in time, what remained is discarded and never repeated.

## Speed

Interpres asks the driver which speed it applied. If it differs by more than 2 %, the port is not opened, and the error says which speed the driver would use. With a smaller difference, which any device accepts, it shows the real one.

A [Pico](../pico.md#pins) has four ports, `uart1`, `uart3`, `uart5` and `uart7`, and its page says their pins. It would change a speed under 96 baud without any error, so Interpres refuses it.

## Reception errors

| Error | Usual cause |
|---|---|
| Framing | Wrong speed or format, or noise |
| Parity | Wrong parity, or noise |
| Break | The line stayed low. Some devices use it as a signal, and a disconnected cable can cause it. |
| Overrun | The computer did not read in time, and bytes were lost |

The driver counts them, but does not say which bytes were wrong.

**Only the FTDI cables and the [Raspberry Pi Pico](../pico.md) are known to count them.** The drivers of the CP210x, the CH340 and MaxLinear always answer 0, and nothing confirms the MCP2221, the CH343 and the CH347. With all of these, Interpres says that the errors are unavailable and records it: no errors shown does not mean that there were none. If one of them counts an error anyway, it is shown. [What can be trusted](../bridges.md#what-can-be-trusted) has the list.

## DTR and RTS

Some boards, such as those with an ESP32 or an Arduino, connect these lines to their reset. Interpres deactivates both as soon as it opens the port. **The kernel activates them for an instant when a port is opened, and no program can avoid it.** If a restart would be a problem, do not connect them.

ModemManager, which many Linux systems include, sends commands to the serial ports that it finds. The [udev rules](../bridges.md) of Interpres tell it to ignore the supported adapters. Without those rules, it can send bytes to your device when you connect the adapter.
