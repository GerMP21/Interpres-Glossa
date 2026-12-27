# Design

## Context

See `proposal.md` for the reasons. What exists:

- `ReadFunction` and `ReadRequest` in `interpres-decoders` can only express functions 01 to 04. `Map` turns registers into named values and joins neighbors in one request.
- `modbus.rs` in the daemon listens and asks on a serial port. Its `Watch` detects other masters, which has no equivalent here.
- `network.rs` opens TCP connections and records them, but it sends any bytes with the general permission to write.

The format comes from the *MODBUS Messaging on TCP/IP Implementation Guide* V1.0b, of the Modbus Organization: a header of 7 bytes (transaction, protocol 0, length and unit), port 502, no CRC, and unit 255 for a device that is directly on the network.

## Goals / Non-Goals

**Goals:**

- Keep the property that a write cannot be built, also here.
- Reuse the maps, the errors and the output of Modbus RTU.

**Non-Goals:**

- Several requests at the same time on one connection, which the guide allows.
- RTU frames inside TCP, which some cheap gateways use. They look similar and need another change.
- Reading the traffic between other computers.

## Decisions

### The same closed types

`TcpRequest` is made from a unit and a `ReadRequest`, the same type that cannot express a write, and gives the bytes for a transaction. The existing 8-byte `bytes()` stays for serial. `take_tcp` separates the messages, and `TcpRequest::read` validates one and gives the same `Data`. The address 0 is a broadcast on a serial line, so `ReadRequest` rejects it; the unit of the network accepts 1 to 247 and 255, and also 0, which some devices use, with the same warning as a unit behind a gateway.

A test goes through every value of the types and checks that no output has a function other than 01 to 04.

### Not over `net tcp send`

Sending through the network messages that already exist was rejected: that way has permission for any bytes, so a mistake could write. The connection of Modbus is opened by the module of Modbus, and nothing else can send through it.

### A polkit action of its own

`eco.interpres.modbus-tcp-read`, which asks for the user's own password each time a device is prepared (`auth_self`), as `modbus-read` does. The message of `modbus-read` says that nobody was heard, which would be false here. The permission is tied to the client, the resolved address, the port and the unit, and ends with the connection.

### Why listening is not replaced by something else

The danger on a serial line is that two masters speak at once and spoil the messages of each other. TCP keeps each conversation apart, so that does not happen. Three dangers stay, each with its own answer:

| Danger | Answer |
|---|---|
| The device accepts few connections, and ours takes the place of the SCADA | One connection, closed by the command when it ends, and in Glossa with a button or when the screen is left. It is said in the confirmation |
| The device is slow and our requests delay the others | One request at a time, 100 ms between them and one second between readings |
| A gateway passes the request to a serial line with another master | Said in the confirmation for units other than 255. A normal gateway waits for its turn |

### The connection

It connects with a limit of 5 seconds and waits 1 second for each answer, or `--wait`, up to 30 seconds. Any failure closes it, except two that leave nothing pending: an exception, with which the device answered (`bus_failure`), and a request that was not sent because it is not allowed (`unsupported`). A repeated reading stops at the first failure: opening again by itself would be a repetition. The address is resolved before the confirmation, so the user confirms the one that is used.

### Name of the bus

`network/modbus/<address>:<port>`, as the other network ports. The session records each request as `modbus.read` with the transport, so the report and the search already know it.

### Glossa

The screen is in **Radios and network**, because no adapter is needed. It shares with the serial one the table of registers and the maps. The word "listen" does not appear.

## Risks / Trade-offs

- [Rule 2 loses a barrier] → Only for the network, where it cannot exist. The functions, the confirmation and the record stay, and the serial line gets a scenario that forbids skipping it.
- [Reading changes some devices, such as counters that return to 0] → The warning that serial reading already has.
- [Anyone in the network can answer for the device] → Said in the manual. The session has the address, and not a proof of identity.
- [Interpres used to look at equipment of others] → No search, one device for each confirmation, and the manual asks for the written permission of the owner.

## Migration Plan

It uses a flag that is off by default. Going back is turning it off. A client that does not know the method is not affected.
