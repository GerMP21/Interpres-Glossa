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

`cdc_acm` answers `TIOCGICOUNT` for every device, but it only counts what the firmware of the device tells it. So a zero proves nothing for the MCP2221 and the CH343 (`1a86:55d3`) either, until a source or the bench says it. The integration notes of the Pico board say that its firmware never tells it.

## Goals / Non-Goals

**Goals:**

- One place for the facts of a bridge, each with its source.
- An unknown fact is visible, and never becomes a favorable one.
- The results of today's MCP2221 do not change.

**Non-Goals:**

- Delivering edges. No bridge of the table can, so there is nothing to try it with; the change that adds the first one does it.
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

### Lines, firmware and I2C

- Kept lines have a number, a reason and, if they belong to a bus, which one. They are refused before the kernel sees the request, and appear in `Lines` as used.
- The minimum firmware is compared with `bcdDevice` of USB. Older bridges are listed but not opened, because hiding them would look like a broken cable.
- `keeps_bus` says whether a write and a read go without releasing the bus. If not, the limit shown as "longest write before a read" says it, and each read of that kind has a notice. Refusing it was rejected, since most sensors accept it.

### How it is tested

No bridge of the table has kept lines, a minimum firmware, 12 bits or sign. The `sim` feature gets one simulated bridge with all of them, and release builds reject it as today.

## Risks / Trade-offs

- [The MCP2221 and other `cdc_acm` bridges lose "no errors", and their detection of binary data] → It was never proven. The bench can confirm it with a wrong speed on purpose, and then the table changes.
- [A mistake in the table refuses a valid voltage] → Only documented voltages are written. The error says which ones the bridge has.
- [Facts that no current bridge uses are code without a real user] → They are small and tested with the simulated bridge. The Pico board, if accepted, needs all of them.
- [The API changes its types] → Nothing was released. The daemon, the CLI and Glossa are installed together.

## Migration Plan

Old sessions are read without `min_raw`. The daemon and the clients must be updated together, as the packages already do.
