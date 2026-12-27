# Design

## Context

See `proposal.md` for the reasons. `BRIDGES`, in `crates/interpres/src/bridges.rs`, already has the limits of I2C and SPI of each model, and the udev rules come from it. The other facts are elsewhere:

| Fact | Today |
|---|---|
| Resolution | `STEPS = 1024` in `adc.rs` |
| Valid scale | Over 1 mV, in `adc::convert` |
| References | 1 to 5.5 V for all, in `adc.rs` |
| Channels | 3, in Glossa's `adc.rs` |
| Voltages | 3.3 and 5 V for all, in `service/bus.rs` |
| Serial errors | "Available" if `TIOCGICOUNT` answers |
| Edges | Always refused, with a text chosen by `slug` |
| Lines, firmware | Not considered |

Linux answers `TIOCGICOUNT` for every one of these serial ports, but that does not mean that somebody counts. Read in Linux 6.18:

| Driver | Bridges | Framing, parity and overrun |
|---|---|---|
| `ftdi_sio` | FTDI | Counted |
| `cp210x` | CP210x | Only with `INPCK`, which Interpres turns off |
| `ch341` | CH340 | Never |
| `xr_serial` | MaxLinear | Never |
| `cdc_acm` | MCP2221, CH343 (`1a86:55d3`), CH347T | What the firmware of the device tells, which no source confirms |

The Pico USB I/O Board is the example of what a new bridge can need. This was first written with its version 0.13, which was never released. Version 0.14 counts serial errors, keeps the I2C bus before a read, has 12 bits and announces edges, but only with its own kernel module, whose drivers have other names (`pico-i2c`, `pico-adc`, `pico-gpio`).

## Goals / Non-Goals

**Goals:**

- One place for the facts of a bridge, each with its source.
- An unknown fact is visible, and never becomes a favorable one.
- The results of today's MCP2221 do not change.

**Non-Goals:**

- Delivering edges. No bridge of the table can, so there is nothing to try it with; the change that adds the first one does it.
- Changing the clock of I2C. In the board that has a variable one, only root can write it, and the daemon never is.
- A notice for bridges that release the I2C bus before a read. It was in the first plan, for version 0.13 of the Pico board. No bridge needs it.
- Reading or setting voltages such as 1.8 V.
- A configuration file for the facts.

## Decisions

### The facts go in the table, not in a file for the user

The table also decides which USB devices may be opened (PRU-23), and a wrong resolution gives a wrong voltage in a signed report. A file would move both to a place without review or tests. What depends on the circuit, such as the reference, is still declared in each operation.

### Asking the kernel for the resolution was rejected

IIO only says it for drivers with buffers, in `scan_elements`, and the MCP2221 has none. Every bridge is in the table anyway. The kernel's value is used to notice a mistake: a raw value outside the range is an error.

### `AdcFacts`

Lowest and highest raw value, accepted references, notes, and what the scale means:

- `Kernel`: always valid.
- `KernelExcept(1.0)`: that exact value is ambiguous. It is the MCP2221.
- `Ignored`: the driver gives a wrong one, so the reference is declared.

The scale is looked for in `in_voltageN_scale`, `in_voltage_scale` and `scale`, and the offset in the equivalent files; these are the names of the kernel's documented interface. A declared reference divides by the number of steps, which is the highest value plus one. The MCP2221 keeps 1 to 5.5 V.

In `AdcReading`, `raw` and `max_raw` become signed and `min_raw` is added. A separate type for signed converters was rejected: every client would need both. In a session, a missing `min_raw` means 0.

A new method `Channels` lists the `in_voltageN_raw` files. Glossa uses it instead of trying three numbers. The note about GP1 and GP3 comes with the reading, and Glossa translates it as it does with other texts of the daemon.

### Facts that can be unknown

Voltages and serial errors have three states: known, known not to, and not known. A `bool` was rejected because somebody would write `false` or `true` without a source. Every value cites its document in `crates/SOURCES.md`; without one, it is "not known".

The voltages apply to the buses that the bridge drives itself. RS-232 and RS-485 stay as they are for serial cables, whose levels depend on the board.

### Serial errors

The daemon combines the table and the kernel: "available" needs both. If the state is not known, a counter that increases is still sent live, because an error that was seen is true. The detection receives no count for those bridges, and then only text is evidence, as with drivers without counters.

### Lines, firmware, drivers and I2C

- Kept lines have a number, a reason and, if they belong to a bus, which one. They are refused before the kernel sees the request, and appear in `Lines` as used.
- The minimum firmware is compared with `bcdDevice` of USB. Older bridges are listed but not opened, because hiding them would look like a broken cable.
- The voltage that the bridge refuses also deletes the one that was declared before, because the user has just said that the circuit has another one.
- A protocol can name the driver that it needs. The driver is the one in sysfs between the bus and the USB device. With another one the bus is not offered, because its facts would be wrong, and the limits of the bridge say which driver is missing. The other buses stay.
- The clock is `Fixed` or a `Range`. In a range, the current one is read from the file `bus_frequency` of the adapter. A request with another clock is refused with the current one and the range. If the file cannot be read, the clock is not known: no session gets one, and no request can ask for one.

### How it is tested

No bridge of the table has kept lines, a minimum firmware, 12 bits, sign, needed drivers or a variable clock. The `sim` feature gets one simulated bridge with all of them, and release builds reject it as today.

## Risks / Trade-offs

- [Every serial bridge but FTDI loses "no errors", and its detection of binary data] → For three drivers it was false, and for `cdc_acm` it was never proven. The bench can confirm it with a wrong speed on purpose, and then the table changes. Turning on `INPCK` could make the CP210x count, but it changes how the driver receives, so it needs the bench too.
- [A mistake in the table refuses a valid voltage] → Only documented voltages are written. The error says which ones the bridge has.
- [Facts that no current bridge uses are code without a real user] → They are small and tested with the simulated bridge. The Pico board, if accepted, needs all of them.
- [The API changes its types] → Nothing was released. The daemon, the CLI and Glossa are installed together.

## Migration Plan

Old sessions are read without `min_raw`. The daemon and the clients must be updated together, as the packages already do.
