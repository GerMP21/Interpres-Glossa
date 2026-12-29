# Design

## Context

See `proposal.md` for the reasons. In the Pico board, 1-Wire is GP11. It is off until root writes `1` in the file `onewire` of the GPIO device, which a udev rule can do. Then the file `onewire_master` has the name of the bus, such as `w1_bus_master1`. The module sends nothing when it starts, unlike other 1-Wire drivers.

The kernel gives 1-Wire in two ways, read in Linux 6.18:

| | Files in `/sys` | Netlink (`w1_netlink.c`) |
|---|---|---|
| Search | Writes a file: root, and `/sys` is read-only for us | Its own command, **which breaks the bus** (see below), or reset, write and read |
| Temperature | `temperature`, of `w1_therm` | Reset, write and read, that we order |
| Repeats | **Up to 5 times** (`W1_THERM_MAX_TRY`) | Never |

A search by the kernel also loads `w1_therm` when it finds a thermometer. That driver then speaks to the device by itself.

## Goals / Non-Goals

**Goals:**

- Everything that Interpres sends is known, recorded and sent once.
- Another family needs only a decoder.

**Non-Goals:**

- Sending free bytes to 1-Wire.
- Alarms, resolution, memory, or measuring every device at the same time.

## Decisions

### Netlink instead of the files

It is the only way that needs neither root nor a writable `/sys`, and it does not repeat. The daemon already may use netlink sockets (`AF_NETLINK` in the unit), and the kernel answers to whoever asked. `libc` constants and our own types are enough for a protocol of four messages; the document is the kernel's `Documentation/w1/w1-netlink.rst`, not its code. If the kernel has no connector for 1-Wire (`CONFIG_W1_CON`), the bus is listed and its state says why it cannot be used: a bus that is missing explains nothing.

Loosening the service, or a helper with root, was rejected: both cost more safety than a thermometer is worth.

### Which bus

The bus is not below the board in `/sys`. Its name comes from the file `onewire_master` of a GPIO device that already passed the check of the bridge, so an internal bus cannot be reached. The name is read again before each operation, because its number changes with each connection. Its identifier is `<bridge>/onewire`.

### Searching without the command of the kernel

The plan was to use it. On 2026-12-28, with Linux 7.3.9 and the emulator, it left the lock of the bus taken when it found a new device. From then on, turning the bus off or disconnecting the board waits forever, and the part of Linux that waits is the one that attends every USB device: **the USB of the computer stops until it restarts.** The machine code of `wire.ko` agrees: to load the driver of a new device, the kernel releases and takes again a lock that this path never took. It is a defect of Linux, not of the module of the board.

So Interpres walks the tree of the numbers itself, with the search of the datasheet (`f0`) and only resets, writes, touches and reads, which know nothing about devices. `interpres-decoders` has the walk, without I/O:

- Each step is a whole search in one message. It chooses the bits that are known and then always 1, and learns until the first bit where every device has a 0. So a device needs as many steps as its number has zeros, about 40, instead of one message for each bit.
- A line that is held low, a device that leaves in the middle, answers of more than 64 devices or 25 seconds end the search with an error. A list that is not whole is never shown as a list.
- Linux never knows the devices, so it does not speak to them, and its files cannot measure them.

Asking the kernel through `/sys/bus/w1/devices/w1_bus_master1/w1_master_search`, which takes the lock, was rejected: it needs root.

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

The record of a search has the command `f0` once, although each step sends it.

### How it is tested

A fake bus for units and containers, with each kind of doubtful answer. In the VM, the emulator has two DS18B20, with 21.5 °C and -10.125 °C, and says each reset that it receives, so the number of attempts can be counted.

## Risks / Trade-offs

- [The module cannot return the errors of USB through 1-Wire: everything looks like silence] → The CRC refuses it, and the text says "no response observed" and never that the sensor is broken.
- [Another program searches with the command of the kernel, and the USB stops] → Interpres cannot prevent it. It is documented, and the defect should be reported to Linux.
- [A search takes longer than the one of the kernel] → About a second for each device, not measured with a real board.
- [Cheap copies of the DS18B20 behave differently] → What does not fit the datasheet is refused, and the bench uses one of each.

## What the kernel was seen to do

With Linux 7.3.9, the real module and the emulator, on 2026-12-28. The document of the kernel does not say any of it:

- The answers to a list of buses have only their numbers, without any status. The ones to a command have a status for each command, and the data in another message.
- A reset where nobody answers gives the status 255, and so does a shorted line. So neither the search nor the measurement can say that the line is shorted, except if nine zeros arrive.
- It works without any capability and as another user, so the unit does not change.
- Its command to search breaks the bus, as said above. The case of the VM turns the bus off after our search, which would not end.

The commands are `onewire show`, `search` and `read` in the CLI, and `search` and `measure` in a script, where `expect -15..-5` is in degrees and never accepts a doubtful 85 °C. The bytes 5 to 7 of the memory are not checked, because the datasheet only calls them reserved.

## Migration Plan

An addition to the API and to the published format. Without the board nothing changes.
