# Design

## Context

Opening a tty can toggle DTR and RTS, which resets some boards. A pseudoterminal does not reproduce electrical errors or those lines.

## Goals / Non-Goals

**Goals:**

- Reception without modifying the bytes.

**Non-Goals:**

- Automatic speed detection and RS-485 direction control.

## Decisions

### Raw mode without echo or conversion

Line discipline must not change data. Text conversion happens only in the client.

### `rustix` instead of `serialport`

It already offers raw mode, any speed, exclusive access and draining. `serialport` would still need our own call for the error counters, and its MPL-2.0 license is not in the dependency policy. Each half of a port works in its own thread, so sending does not stop reception.

### Read back what the driver applied

Drivers change what they cannot do without an error. A difference of up to 2 % in speed is accepted and shown, since a CP210x uses 115385 for 115200. Anything else is refused.

### Listening starts the capture

`Monitor` opens the port, records and returns the live data from the first byte. `Send` needs an open port, so its answer is always recorded.

### ModemManager must not see the ports

It is installed on this PC and sends commands to the serial ports that it finds, which would break "listening sends nothing". The udev rules set `ID_MM_PORT_IGNORE`.

### Declare the DTR and RTS policy

Keep them inactive as soon as the port opens and warn that a pulse at opening may be unavoidable with some drivers.

### The user declares the electrical level

A USB adapter's identifier does not prove whether its output is TTL or RS-232. Ask before enabling transmission. RS-232 has no single voltage, so the API uses 12000 mV as its code and the write log says `RS-232`.

## Risks / Trade-offs

- [Connecting RS-232 to a TTL port damages the target] → Show the declared level and wiring before enabling transmission.
