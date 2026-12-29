# Design

## Context

See `proposal.md` for the reasons. `pc-514` prepared the table of bridges with this board as its example: resolution, voltages, kept lines, needed drivers, minimum firmware, clock in a range and serial errors. What the board does is in the `INTEGRATION.md` of its repository, read at the commit `a287892` of 2026-12-28. Its author has not tried it with a real Pico either: "seen" there means with the drivers of Linux 7.0 and an emulator.

| Bus | Node, below the USB device | Driver |
|---|---|---|
| I2C | `:1.0/dln2-i2c*/i2c-*`, adapters `pico-i2c-*` and `pico-i2c2-*` | `pico-i2c` |
| SPI | `:1.0/dln2-spi*/…/spidev*.0` to `.3` | `dln2-spi` |
| GPIO | `:1.0/dln2-gpio*/gpiochip*`, label `pico-gpio` | `pico-gpio` |
| ADC | `:1.0/dln2-adc*/iio:device*` | `pico-adc` |
| Serial ports | interfaces 1, 3, 5 and 7 | `cdc_acm` |
| Logic analyzer | interface 9 | `cdc_acm` |

What limits the design: the daemon is not root, and its service sees `/sys` as read-only.

## Goals / Non-Goals

**Goals:**

- One row of the table, with code only for what no other bridge has.
- No risk for the other bridges while the board is experimental.

**Non-Goals:**

- Supporting the board without its module. SPI needs it anyway, and without it the I2C bus is released before a read and GPIO edges get lost in silence.
- Writing in `/sys`, or loosening the service to do it.
- Pull resistors, debouncing, open drain and the choice of the I2C clock.
- Other firmwares for the Pico, or other boards with an RP2040.

## Decisions

### An exception, with its own decision record

ADR 0017 extends 0005: the tool accepts one microcontroller board, with this firmware, as an experimental bridge. The product still does not need, sell or make one. `CLAUDE.md` changes in the same task, so both never disagree.

### The firmware, its rule and its module stay in their repository

The user installs them from there. Copying the module to `kernel/` was rejected: two copies would diverge, and its author is the same person. Interpres only says what is missing, with the name of the driver.

### The flag turns off the serial ports too

The CH347 keeps its serial port without its flag. Here everything is off, because the pins are shared: a serial port that opens takes two of them until the board is disconnected. So an experimental bridge gets a second fact: whether its serial ports need the flag.

A board with the flag off is listed without buses. Today an entry exists only if it has a node to offer, so the discovery keeps the bridge and filters its buses.

### Facts of the table

- Vendor and product `1d50:6170`, minimum firmware `0x0015`. The version 0.14 was never released, so supporting it helps nobody.
- I2C from 50 kHz to 1 MHz, 256 bytes in each direction. Silence is `ENXIO`, and is not ambiguous.
- SPI modes 0 to 3, from 20 kHz to 50 MHz, 4096 bytes, CS active low.
- ADC from 0 to 4095, scale of the kernel, reference of 3.3 V, channels 0 to 2. Channel 3 is the supply of the board: a declared reference would give a false voltage for it.
- 3.3 V only, and serial errors are counted.
- Serial ports from 96 baud. The firmware changes a slower speed without any error, so it is refused before.

### Kept lines

GP4 and GP5 (I2C), GP16 to GP19 (SPI), GP0, GP1, GP8, GP9 and GP12 to GP15 (serial ports), GP23 and GP24 (the Pico). GP16, GP18 and GP19 look free while SPI is idle, and a serial port whose pin is GPIO opens and moves nothing, without an error. Keeping the serial pins only while their port is open was rejected: another program may have opened it, and the daemon cannot know.

GPIO keeps GP2, GP3, GP6, GP7, GP10, GP11, GP20 to GP22 and GP25 to GP28. If one is in use by the second I2C bus, an SPI chip, 1-Wire, PWM or the ADC, the kernel says `EBUSY`.

### Names of the buses

`i2c` and `i2c2`, `spi` and `spi-cs1` to `spi-cs3`, `uart1`, `uart3`, `uart5` and `uart7`, `gpio` and `adc`. The number of an I2C bus comes from the name that the driver gives to its adapter, by a fact of the bridge. The documentation says the pins of each serial port, since nobody would guess them from its number.

### Choosing the GPIO chip

Linux makes a second chip from the PWM channels, whose parent and driver are the same. They differ in the label, which only the node says. The daemon asks for it (`GPIO_GET_CHIPINFO`, which changes nothing) when it finds the chip, and does not offer one with another label. If the node cannot be read yet, the next look decides.

### What is off until root turns it on

The second I2C bus and the SPI chips are turned on by a udev rule of the user, which the firmware's README has. The page of the board shows it. Installing it with Interpres was rejected: it takes pins away from GPIO, which only the user can decide. The page also says that every connected SPI chip must be turned on before using any, and that each extra one needs a pull-up resistor.

### RS-485

The firmware has a second version that controls the direction in its first two ports, with GP2 and GP10. Only its product name says it, so the limits read it. The board itself refuses those two lines.

### How it is tested

- Units and containers: the fake sysfs gets this board, with one and two chips and buses, with and without module and flag.
- VM: `tests/docker` compiles the emulator of the firmware at a fixed commit, as it does with `btvirt`. It attaches to `vhci_hcd`, so the kernel sees the USB device and the real module works. The module is compiled for the kernel of the VM and loaded only there. If something is missing in the kernel of a computer, the case says it with `note:`.

## Risks / Trade-offs

- [The emulator is not a Pico: no electricity, timing or real USB] → The flag stays off and the notice stays until the bench. The tasks of the bench are separate.
- [Outputs stay on while the computer sleeps, or after it shuts down if the USB keeps its power] → Documented in the page of the board and in `docs/safety.md`. Interpres already releases them when its client leaves or the service stops.
- [Inputs of the board have a pull-down of about 50 kΩ, so reading a line loads the circuit] → A limit of the bridge says it.
- [The identifier `1d50:6170` is new and the firmware can change] → The minimum version and the names of the drivers must match, or nothing but the serial ports is offered.
- [Eight pins less for GPIO] → Thirteen are left. It can change if somebody needs them.

## Migration Plan

Nothing changes for the other bridges. Turning off the flag removes the board.
