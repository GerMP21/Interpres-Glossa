# Design

## Context

See `proposal.md` for the reasons. In the Pico board, 1-Wire is GP11. It is off until root writes `1` in the file `onewire` of the GPIO device, which a udev rule can do. Then the file `onewire_master` has the name of the bus, such as `w1_bus_master1`. The module sends nothing when it starts, unlike other 1-Wire drivers.

The kernel gives 1-Wire in two ways, read in Linux 6.18:

| | Files in `/sys` | Netlink (`w1_netlink.c`) |
|---|---|---|
| Search | Writes a file: root, and `/sys` is read-only for us | A message |
| Temperature | `temperature`, of `w1_therm` | Reset, write and read, that we order |
| Repeats | **Up to 5 times** (`W1_THERM_MAX_TRY`) | Never |

A search makes the kernel load `w1_therm` when it finds a thermometer. That driver then asks the device for its power mode and its resolution, by itself. They are commands that only read.

## Goals / Non-Goals

**Goals:**

- Everything that Interpres sends is known, recorded and sent once.
- Another family needs only a decoder.

**Non-Goals:**

- Sending free bytes to 1-Wire.
- Alarms, resolution, memory, or measuring every device at the same time.

## Decisions

### Netlink instead of the files

It is the only way that needs neither root nor a writable `/sys`, and it does not repeat. The daemon already may use netlink sockets (`AF_NETLINK` in the unit), and the kernel answers to whoever asked. `libc` constants and our own types are enough for a protocol of four messages; the document is the kernel's `Documentation/w1/w1-netlink.rst`, not its code. If the kernel has no connector for 1-Wire (`CONFIG_W1_CON`), the bus is not offered, and says why.

Loosening the service, or a helper with root, was rejected: both cost more safety than a thermometer is worth.

### Which bus

The bus is not below the board in `/sys`. Its name comes from the file `onewire_master` of a GPIO device that already passed the check of the bridge, so an internal bus cannot be reached. The name is read again before each operation, because its number changes with each connection. Its identifier is `<bridge>/onewire`.

### Measuring

With the commands of the bus, never those of a device, because for a lonely device the kernel skips its number, and a second one that was connected later would answer at the same time:

1. Reset, and write `55`, the number and `44` (measure).
2. Wait 750 ms, the longest time of the datasheet, with the bus free. The board has no parasite power, so nothing must hold the line.
3. Reset, write `55`, the number and `be`, and read 9 bytes.

A reset without an answer ends the operation. Waiting only what the resolution needs was rejected: it is not known before reading.

### The decoder

`interpres-decoders` gets the number of a device (family, CRC) and the nine bytes of a DS18B20, only from its datasheet, which goes in `SOURCES.md`. Nothing from `w1_therm`. The CRC of nine zeros is valid, so the fixed bits of the configuration byte are checked too. Only the family `28` is read. The others appear with their number and without a guess of what they are.

85 °C is what the device has when powered. It can also be a real temperature, so it is a notice and not an error.

### Permission

A search and a measurement go through the single authorization point, with 3.3 V declared, like the command of an SHT31 in `pc-511`. Interpres cannot tell a harmless command from another one, and has no exceptions.

The commands that `w1_therm` sends when a thermometer appears are not ours and cannot be recorded one by one. The record of the search says that the kernel does it, and the page explains it.

### How it is tested

A fake bus for units and containers, with each kind of doubtful answer. In the VM, the emulator has two DS18B20, with 21.5 °C and -10.125 °C, and says each reset that it receives, so the number of attempts can be counted.

## Risks / Trade-offs

- [The module cannot return the errors of USB through 1-Wire: everything looks like silence] → The CRC refuses it, and the text says "no response observed" and never that the sensor is broken.
- [`w1_therm` sends commands by itself] → Only after a search with permission, only to thermometers, and only reads. It is documented.
- [Any program of the computer can read the files of `w1_therm`, which measures] → It is how Linux works. The kernel does not mix two operations of the bus, but one of them could measure between our two steps, which gives a valid value.
- [Cheap copies of the DS18B20 behave differently] → What does not fit the datasheet is refused, and the bench uses one of each.

## Migration Plan

An addition to the API and to the published format. Without the board nothing changes.
