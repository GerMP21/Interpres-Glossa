# Design

## Context

The kernel offers this traffic in the monitor channel of its Bluetooth sockets. In `net/bluetooth/hci_sock.c`, read on 2026-12-23, opening that channel requires `CAP_NET_RAW` and does not allow choosing one adapter: it delivers everything from every Bluetooth device, such as a keyboard or headphones. Pairing keys can also pass through it.

The safety rules say that the only capability of the daemon is `CAP_NET_ADMIN`.

## Goals / Non-Goals

**Goals:**

- The daemon does not gain privileges.
- What does not belong to the chosen device never reaches the disk or the daemon.

**Non-Goals:**

- Listening to devices that talk to each other, which needs special hardware.
- Classic Bluetooth, audio, decrypting traffic or sending anything.

## Decisions

### Separate helper instead of another capability in the daemon

The helper runs as another user, not root, with only `CAP_NET_RAW`. It opens the channel, only reads, filters and delivers the result to the daemon through a socket that nobody else can open. It accepts two orders: start with one address, and stop. Giving the capability to the daemon was rejected because the program that talks to every client would then be able to see all network traffic.

### The helper filters, not the daemon

It keeps the advertisements and the connection of the chosen address, and changes of the radio's state. It follows the connection's number to its address. When it cannot tell to whom a packet belongs, it discards and counts it.

### Known packets only

A list says which commands and events can be saved. Those that carry keys are not on it, and an unknown one is discarded and counted. A list of what to remove would let through whatever nobody thought of.

### systemd starts the helper

The daemon connects to `/run/interpres-ble-capture.sock`, which only the `interpres` user can open, and systemd starts one helper with that connection. The daemon needs no permission to start programs. There is one capture at a time, of an hour and 256 MiB at most, and it ends if the client or the daemon leaves.

The helper needs the network namespace of the computer, because the kernel has Bluetooth only there. `RestrictAddressFamilies=AF_BLUETOOTH` prevents it from opening anything else.

### Capture first, connect after

A connection that already existed cannot be tied to an address, so it is left out and the result says so. Glossa disconnects, starts the capture and connects again.

### The Linux variant of btsnoop

`btmon` and Wireshark open it. The daemon writes the file, so sessions still have one owner. The file is `trafico-N.btsnoop`. One that a crash cut keeps its whole packets.

## Risks / Trade-offs

- [A failure in the filter saves data of others] → Keep the filter pure and small, and test it with traffic of several devices and with pairings.
- [The capture has personal data of the chosen device] → Warn before starting and exporting.
- [A new privileged program] → No network access, no files and a time limit; review it as part of PRU-25.
