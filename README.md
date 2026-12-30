# Interpres and Glossa

**English** | [Español](README-ES.md)

Find out what a circuit, a machine or a device is saying, from a Linux laptop. Connect a [Raspberry Pi Pico H](#get-started-with-a-raspberry-pi-pico-h) or another USB adapter, read I2C, SPI, serial, CAN or Modbus, and give your client a report of what you saw.

> **Nothing has been accepted on real hardware yet.** Everything was tested with simulated devices, and part of it in a virtual machine. Read [what was tested](docs/guide/what-was-tested.md) before you rely on it.

![Glossa showing the faults of a simulated machine](crates/glossa/tests/screenshots/sessions-can-faults-1200.png)

<details>
<summary>More screens, also with simulated devices</summary>

![The first page of Glossa, with the adapters on the left](crates/glossa/tests/screenshots/sessions-home-1200.png)

![Signals of the logic analyzer in Glossa](crates/glossa/tests/screenshots/sessions-logic-decoded-1200.png)

</details>

- [Install](#install)
- [Get started with a Raspberry Pi Pico H](#get-started-with-a-raspberry-pi-pico-h)
- [Try it without hardware, or with only a USB cable](#try-it-without-hardware-or-with-only-a-usb-cable)
- [What you need for each task](#what-you-need-for-each-task)
- [How to](#how-to)
- [Safety](#safety)
- [What it cannot do](#what-it-cannot-do)
- [How it works](#how-it-works)
- [Help](#help)
- [Development](#development)
- [Licenses](#licenses)

Everything else is in the [wiki](https://github.com/GerMP21/Interpres-Glossa/wiki), which is made from the [manual](docs/README.md) of this repository.

## What it is

| Program | What it is for |
|---|---|
| **Interpres** | The service that uses the hardware. It applies every safety rule. |
| **Glossa** | The application with windows, in English and Spanish. |
| **`interpres-cli`** | The same for terminals, SSH and scripts. |

It is for technicians who diagnose boards, sensors, machinery or industrial networks, and have to show later what they saw. You should know how to use a multimeter.

- **It uses common USB adapters** and the drivers that Linux already has.
- **It records every operation**, and counts what was lost.
- **It says what it does not know**, instead of guessing.
- **It works without the Internet**, without accounts and without statistics.

## Install

For Arch Linux, CachyOS and others with pacman. There are no packages to download yet, so you compile them. You need Git, Docker, about 10 GB of disk and an Internet connection.

**1. Compile.** It happens in a clean container:

```bash
git clone https://github.com/GerMP21/Interpres-Glossa.git
cd Interpres-Glossa
packaging/arch/build
```

**2. Install and start the service:**

```bash
sudo pacman -U target/packages/interpres-0*.pkg.tar.zst target/packages/interpres-cli-*.pkg.tar.zst target/packages/glossa-*.pkg.tar.zst
sudo systemctl enable --now interpres
```

**3. Check it.** If an adapter was already connected, disconnect it and connect it again first.

```bash
interpres-cli status    # the service runs
interpres-cli bridges   # the adapters that it found
glossa                  # the application
```

**4. Turn on only what you need.** CAN and Modbus are off in a new installation. To use them, put these lines in `/etc/interpres/flags.toml`, and run `sudo systemctl restart interpres`:

```toml
can_listen = true
modbus_read = true
```

[The complete guide](docs/installation-pc.md) has the optional programs, how to update and how to remove it. On a computer without a screen, use `packaging/arch/build --without-glossa`. The OnePlus 6 is [planned](docs/installation-phone.md).

## Get started with a Raspberry Pi Pico H

One cheap board and its [firmware](https://github.com/GerMP21/pico-io-bridge) give almost everything that a circuit of 3.3 V needs. **It is the way to start that we propose.**

> It is experimental, and off until you turn it on. It was only tested with an emulator: **nobody has used a real one with Interpres yet.** The firmware has no release to download yet, so you build it or take the last one that was compiled.

With only the board, its cable and some wires, you can:

- turn on its LED, and send bytes from one of its pins to another, to learn each bus without risking a circuit;
- count the pulses of a signal, and make one;
- measure from 0 to 3.3 V;
- see 16 signals at once with its logic analyzer, and decode them.

Add a sensor, a thermometer, a servo, a flash memory or the serial console of another board, and it reads, moves or copies them.

1. [Prepare the board](docs/pico.md#prepare-it): its firmware, its rule and its kernel module.
2. Put `pico = true` in `/etc/interpres/flags.toml`, and run `sudo systemctl restart interpres`.
3. Connect it with nothing in its pins, and look at it with `interpres-cli bridges`.

- **All its pins are of 3.3 V. 5 V destroys it.** Measure your circuit first.
- **It is not for CAN, RS-232, RS-485 or machines.** It has no isolation.
- **Not a Pico 2**, which has another chip.

[Everything that works with only a Raspberry Pi Pico H](docs/guide/with-a-raspberry-pi-pico.md)

## Try it without hardware, or with only a USB cable

### With nothing connected

The repository has sample recordings. From its root, this shows the faults of a simulated machine:

```console
$ interpres-cli j1939 monitor --file tests/data/machine.log --changes --pgn 65226
    0.400000  00     65226   no active faults
    6.400000  00     65226   1 active fault, amber warning lamp on
    6.400000  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), once
    8.500000  00     65226   2 active faults, red stop lamp on, amber warning lamp on
    8.500000  00     65226     SPN 110 FMI 0: Engine coolant temperature, above normal (most severe), 2 times
    8.500000  00     65226     SPN 100 FMI 1: Engine oil pressure, below normal (most severe), once
```

And this decodes a capture of an I2C bus:

```console
$ interpres-cli logic decode tests/data/captures/i2c.sr i2c --scl SCL --sda SDA
0.0000350 s  start, 0x76 write, ack, 0xd0, ack, restart, 0x76 read, ack, 0x60, nack, stop
0.0004975 s  start, 0x42 write, nack NO ANSWER, stop
Problems:
  samples 1175 to 1184: nack NO ANSWER
15 results in 1225 samples at 2 MHz.
```

You can also use the radios and the network of the computer:

| What | Command |
|---|---|
| See which WiFi networks reach this place | `interpres-cli wifi scan` |
| Find Bluetooth LE sensors | `interpres-cli ble scan` |
| Receive what a board sends by UDP | `interpres-cli net udp listen 5005` |
| Connect to a device by TCP | `interpres-cli net tcp connect 192.168.1.40:80` |

[Everything that works with nothing connected](docs/guide/with-nothing-connected.md)

### With only a USB cable

If your board has a USB to serial chip, the cable is enough to use its **serial console**. Many boards with an ESP32 or ESP8266 have one, and so do many copies of Arduino. You can:

- read what the board says while it starts, and find its speed;
- send commands to it, with your permission;
- record it and make a report.

It works with the chips CP210x, CH340, FTDI and some of MaxLinear. `interpres-cli bridges` shows the board if its chip is known.

- **A cable alone gives no I2C, SPI, GPIO or CAN.** Those need an adapter.
- **An original Arduino Uno, and a Raspberry Pi Pico with another program than [this firmware](docs/pico.md), do not appear**, because they have another type of USB.
- **Opening the port can restart the board.**

[Everything that works with a USB cable](docs/guide/with-a-usb-cable.md)

## What you need for each task

| To work with | You need | Tested |
|---|---|---|
| Serial consoles, UART and RS-232 | An FTDI, CP210x, CH340, MaxLinear or MCP2221 adapter, of the right voltage, or a [Raspberry Pi Pico](docs/pico.md) at 3.3 V | Simulated; with the Pico also in a virtual machine |
| I2C sensors and memories | MCP2221, CP2112 or a [Raspberry Pi Pico](docs/pico.md) | Simulated and virtual machine |
| GPIO | MCP2221, CP2112 or a [Raspberry Pi Pico](docs/pico.md), the only one that announces edges | Simulated and virtual machine |
| Analog inputs | MCP2221 or a [Raspberry Pi Pico](docs/pico.md) | Simulated; with the Pico also in a virtual machine |
| Sensors of 4 to 20 mA | A resistor and an MCP2221, alone or with an ADS1115. [Read how to connect it first](docs/protocols/current-loop.md) | Simulated |
| SPI, and copies of flash memories | CH341A. Some drive 5 V: [measure it first](docs/protocols/spi.md#ch341a). Or a [Raspberry Pi Pico](docs/pico.md), at 3.3 V | Simulated; with the Pico also in a virtual machine |
| CAN, J1939 and ISOBUS (off) | An isolated adapter with candleLight or CANnectivity firmware | Simulated; CAN also in a virtual machine |
| Modbus RTU (off) | An isolated RS-485 adapter with one of the serial chips | Simulated |
| DS18B20 thermometers, through 1-Wire | A [Raspberry Pi Pico](docs/pico.md) and a [resistor](docs/guide/read-a-thermometer.md) | Simulated and virtual machine |
| PWM signals, for a servo or an LED | A [Raspberry Pi Pico](docs/pico.md), and Linux 6.17 or later. [Never on a machine](docs/protocols/pwm.md) | Simulated and virtual machine |
| Signals in time | An FX2 logic analyzer or a [Raspberry Pi Pico](docs/pico.md), and `sigrok-cli` | Simulated; with the Pico also in a virtual machine |
| Modbus TCP (off) | The network of the computer | Simulated |
| Radio spectrum (off) | An RTL-SDR receiver, and the package `rtl-sdr` | Simulated, and tried once with a real receiver |
| Radio sensors of 433 and 915 MHz (off) | The same receiver, and also the package `rtl_433` | Simulated. A real receiver heard none yet |
| Sensors of a Meshtastic mesh, through LoRa (off) | A board with that firmware, such as the Heltec WiFi LoRa 32 V3, its antenna, and the package `interpres-lora-reader`. [The board transmits by itself](docs/protocols/lora.md#your-board-can-transmit) | Simulated |
| Bluetooth LE | The Bluetooth of the computer | Simulated and virtual machine |
| WiFi, UDP and TCP | The network of the computer | Simulated |

The CH347, the [Raspberry Pi Pico](docs/pico.md) with its own firmware, and infrared are experimental, and off. Before you buy, read [what to buy](docs/guide/what-to-buy.md) and [what each adapter gives](docs/guide/with-each-adapter.md).

## How to

The names of the adapters, such as `mcp2221-0001`, are examples. `interpres-cli bridges` has yours. Each guide also explains how to do it with Glossa.

### Find an I2C sensor

Measure first: the adapter and the sensor must use the same voltage. Join GND, SDA and SCL, and then:

```bash
interpres-cli i2c scan mcp2221-0001/i2c
interpres-cli i2c profile mcp2221-0001/i2c 0x76 bme280 --voltage 3.3
```

The second command shows the temperature, pressure and humidity of a BME280. It also knows the [INA219, ADS1115, SHT31 and DS3231](docs/chip-profiles.md). A scan sends a short message to every address, so do not use it on a circuit that you do not know. [Complete guide](docs/guide/find-an-i2c-sensor.md)

### Read a serial console

Join GND to GND, and the TX of the board to the RX of the adapter. With only a USB cable, skip this. Restart the board while the first command looks for the speed:

```bash
interpres-cli uart detect mcp2221-0001/uart0
interpres-cli uart monitor mcp2221-0001/uart0 --baud 115200
```

A line with a negative voltage is RS-232, and destroys a 3.3 V or 5 V adapter. [Complete guide](docs/guide/read-a-serial-console.md)

### See the faults of a machine

> Read [Safety with machinery](docs/safety.md) first. You need the owner's authorization in writing, and an isolated adapter.

It works with machines that speak J1939, such as many tractors, harvesters and trucks. It only listens:

```bash
interpres-cli can monitor candlelight-0001/can0 --bitrate 250000
interpres-cli j1939 monitor candlelight-0001/can0 --changes --pgn 65226
```

Guides: [listen to CAN](docs/guide/listen-to-can.md) and [see the faults](docs/guide/see-machine-faults.md)

### Read Modbus

> Read [Safety with machinery](docs/safety.md) first. Reading sends requests, and on a network that already has a master that can stop a pump or an inverter.

Listen first, which sends nothing. Read only if nobody else asks on that network:

```bash
interpres-cli modbus sniff ftdi-A50285BI/uart0 --baud 9600
interpres-cli modbus read ftdi-A50285BI/uart0 holding 100 2 --baud 9600 --device 5 --voltage rs485
```

A device of the network needs no adapter. Nothing can be listened to first, so ask who else uses it:

```bash
interpres-cli modbus tcp read 192.168.1.50 holding 100 2
```

[Complete guide](docs/guide/read-modbus.md)

### Make a report for a client

```bash
interpres-cli session open "Pump 2, client A"
# Do the work, and then:
interpres-cli session close
interpres-cli session list
interpres-cli session report 20261225-093000 --technician "Your name" --client "Client A" --equipment "Pump 2"
```

The report opens in any browser. Add `--language es` to have it in Spanish. Read it before you send it, because it can have passwords or private data. [Complete guide](docs/guide/deliver-a-report.md)

### More

- [Copy a flash memory](docs/guide/copy-a-flash-memory.md)
- [Look at a signal](docs/guide/look-at-a-signal.md)
- [Guide somebody remotely](docs/guide/guide-somebody-remotely.md)

## Safety

No setting changes these rules:

- **CAN only listens.** The code to send does not exist, and an adapter that does not confirm its listen-only mode is not used.
- **Modbus never writes.** It reads only with your password, and on a serial line it listens first.
- **Flash memories are only read.** They cannot be erased or programmed.
- **Every write to a circuit needs a voltage and a permission**, and is recorded before it happens. It is never repeated by itself.
- **The internal buses of the computer are not touched.**
- **Remote access is off**, and only lets somebody look.

Three things depend on you: the voltage, the isolation of the adapter and the authorization of the owner. **Nobody has proved with instruments yet that an adapter is silent on CAN**, so do not use it on a machine that matters. [All the rules](docs/guide/the-safety-rules.md)

## What it cannot do

- Send on CAN, clear the faults of a machine or write to its registers.
- Measure the voltage of a circuit before you connect it.
- Work with circuits of 1.8 V.
- Say which part is broken. It shows what was observed, and the conclusion is yours.
- CAN FD, OBD-II, LIN, JTAG or SWD, for now.
- Work on Windows, macOS, Android or iPhone.

[The complete list, and why](docs/guide/what-it-cannot-do.md)

## How it works

```text
 Glossa ----------+     +-----------+     +------------+     +---------+
                  +---> | Interpres | --> | drivers of | --> | USB     | --> circuit
 interpres-cli ---+     | (service) |     | Linux      |     | adapter |
                        +-----------+     +------------+     +---------+
                              |
                              v
                      sessions on the disk
```

Only Interpres opens the adapters, so its safety rules also apply to any other program that uses it. There are two exceptions to the drivers: the logic analyzer, which `sigrok-cli` operates, and the radio receiver, which `rtl_power` and `rtl_433` operate. [More about the parts](docs/guide/the-parts.md)

## Help

| You see | Do this |
|---|---|
| Interpres is not running | `sudo systemctl start interpres`. If it stops again, `journalctl -u interpres -n 50` says why. |
| `No bridges connected` | See whether `lsusb` has the adapter. If it does not, change the cable: many only charge. |
| `permission_denied` on a write | Nothing could ask for your password. [Install an agent](docs/security.md#who-asks-for-the-password). |
| `unsupported` | The adapter cannot do it, or [the function is off](docs/installation-pc.md#turn-on-what-is-off). |
| `no_response` | Check the address, the supply, the cable and the speed. It does not mean that the device is broken. |

There are more in [troubleshooting](docs/guide/troubleshooting.md) and in [questions](docs/guide/questions.md).

To report a problem, [open an issue](https://github.com/GerMP21/Interpres-Glossa/issues) with what you did, what you saw, the model of the adapter and what `interpres-cli status` says. **Do not attach a session** without looking at it, because it can have private data. If you try a real adapter, tell us also if it works.

## Development

Requires stable Rust, `just`, `reuse`, `cargo-deny` and `cargo-audit`. Glossa also needs GTK 4.24, libadwaita 1.10, `blueprint-compiler` and `gettext`; its tests need `weston`, `dbus-daemon` and the locales `en_US.UTF-8` and `es_UY.UTF-8`.

```bash
cargo build             # daemon, CLI and libraries, without GTK
cargo build -p glossa   # graphical app
just check              # every check; run it before committing
just screenshots        # every screen against its reference picture
just docker-test        # tests in an isolated container; needs Docker
```

To check without the Internet, run `AUDIT_FLAGS=--no-fetch just check`. Read also [how to contribute](CONTRIBUTING.md), the [roadmap](docs/roadmap.md) and the [design decisions](docs/adr/README.md).

## Licenses

Everything that we wrote for Interpres and Glossa is under either of these licenses, at your choice:

- MIT ([LICENSE-MIT](LICENSE-MIT))
- Apache License 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

These parts have their own license:

| Directory | Content | License |
|---|---|---|
| `kernel/` | Kernel modules and patches. The CH347 driver is by Alexey Starikovskiy. | GPL-2.0-only; new drivers and device tree overlays, GPL-2.0-only OR MIT |
| `helpers/lora-reader/` | Reader of the LoRa boards, a separate program | GPL-3.0-only |
| `docs/session-format/` | Specification of the session format | CC-BY-4.0 |
| `tests/data/` | Sample traffic and sessions | CC0-1.0 |

To capture with a logic analyzer, Interpres runs `sigrok-cli`, and for the radio receiver, `rtl_test`, `rtl_power` and `rtl_433`. They are separate programs under the GPL that you install yourself. They are not part of this project, and everything else works without them. The reader of the LoRa boards, `interpres-lora-reader`, is another separate and optional program. It is ours, and under GPL-3.0-only.

Meshtastic® is a registered trademark of Meshtastic LLC. This project is not affiliated with it nor endorsed by it.

Each file states its license in an SPDX header or in `REUSE.toml`. Full texts are in `LICENSES/`. [`crates/SOURCES.md`](crates/SOURCES.md) says where the data and formats that we did not invent come from.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions. A contribution to one of the parts of the table has the license of that part. To contribute, read [CONTRIBUTING.md](CONTRIBUTING.md).
