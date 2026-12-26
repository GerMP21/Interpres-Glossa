# Interpres and Glossa

A protocol tool for technicians on Linux phones and laptops. It works with I2C, SPI, UART, GPIO, CAN, Modbus, BLE and network devices through kernel drivers and USB bridges.

- **Interpres**: the daemon, sole owner of the hardware.
- **Glossa**: the GTK4 and libadwaita app.
- **CLI**: a command-line client of the same daemon.

This project is at an early stage. The daemon and the [CLI](docs/cli.md) work with simulated devices and have not been accepted on real hardware yet. [Glossa](docs/glossa.md) has the same limit. Read the [wiki](https://github.com/GerMP21/Interpres-Glossa/wiki) or the [manual](docs/README.md), which are the same, the [roadmap](docs/roadmap.md) and the [design decisions](docs/adr/README.md).

To install it, read [INSTALL.md](INSTALL.md).

## Development

Requires stable Rust, `just`, `reuse`, `cargo-deny` and `cargo-audit`. Glossa also needs GTK 4.24, libadwaita 1.10, `blueprint-compiler` and `gettext`; its tests need `weston`, `dbus-daemon` and the locales `en_US.UTF-8` and `es_UY.UTF-8`.

```bash
cargo build             # daemon, CLI and libraries, without GTK
cargo build -p glossa   # graphical app
just check              # every check; run it before committing
just screenshots        # every screen against its reference picture
just docker-test        # tests in an isolated container; needs Docker
```

`cargo audit` downloads the advisory database. To check offline with the last downloaded copy, run `AUDIT_FLAGS=--no-fetch just check`.

## Licenses

Everything that we wrote for Interpres and Glossa is under either of these licenses, at your choice:

- MIT ([LICENSE-MIT](LICENSE-MIT))
- Apache License 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

These parts have their own license:

| Directory | Content | License |
|---|---|---|
| `kernel/` | Kernel modules and patches. The CH347 driver is by Alexey Starikovskiy. | GPL-2.0-only; new drivers and device tree overlays, GPL-2.0-only OR MIT |
| `docs/session-format/` | Specification of the session format | CC-BY-4.0 |
| `tests/data/` | Sample traffic and sessions | CC0-1.0 |

To capture with a logic analyzer, Interpres runs `sigrok-cli`, a separate program under the GPL that you install yourself. It is not part of this project, and everything else works without it.

Each file states its license in an SPDX header or in `REUSE.toml`. Full texts are in `LICENSES/`. [`crates/SOURCES.md`](crates/SOURCES.md) says where the data and formats that we did not invent come from.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this project by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions. A contribution to one of the parts of the table has the license of that part. To contribute, read [CONTRIBUTING.md](CONTRIBUTING.md).
