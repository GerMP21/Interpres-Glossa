<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Read a serial console

**You need:** a serial adapter, or [only a USB cable](with-a-usb-cable.md) if the board has a USB chip that is known.

## Connect

Skip this if you use only a cable.

1. **Measure the line that transmits, against GND**, when nobody speaks. About 3.3 V or 5 V is TTL. **A negative voltage is RS-232, and destroys a TTL adapter.**
2. Join GND to GND, and the TX of the board to the RX of the adapter.
3. To only listen, connect nothing else. Do not join the supplies.

## With Glossa

1. Open **Serial port**, choose the speed, and press **Listen**. Nothing is sent.
2. If you do not know the speed, press **Find the speed** and restart the board meanwhile.

![A serial console in Glossa](../images/sessions-uart-1200.png)

## With the terminal

Find the speed. The board has to be sending something, so restart it now:

```bash
interpres-cli uart detect mcp2221-0001/uart0
```

Then listen:

```console
$ interpres-cli uart monitor mcp2221-0001/uart0 --baud 9600 --seconds 1
ST,+00012.5 kg
```

Without `--seconds`, it continues until Ctrl+C. Routers and boards with Linux usually use 115200.

## To type

In Glossa, press **Enable sending…**. In the terminal:

```console
$ interpres-cli uart send mcp2221-0001/uart0 version --baud 115200 --ending cr --voltage 3.3
U-Boot 2024.01
```

It asks for the voltage and your password, and is recorded before it is sent.

## If you see

| | Try |
|---|---|
| Nothing | Exchange RX and TX, and check that GND is joined |
| Strange characters | Another speed, or another format, such as `--format 7E1` |
| Text with holes | A shorter cable, or a lower speed if the board permits it |

More in [serial ports](../protocols/uart.md).
