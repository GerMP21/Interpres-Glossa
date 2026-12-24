# Interpres and Glossa

A protocol tool for technicians on Linux phones and laptops. It works with I2C, SPI, UART, GPIO, CAN, Modbus, BLE and network devices through kernel drivers and USB bridges.

- **Interpres**: the daemon, sole owner of the hardware.
- **Glossa**: the GTK4 and libadwaita app.
- **CLI**: a command-line client of the same daemon.

This project is at an early stage. The daemon and the [CLI](docs/cli.md) work with simulated devices and have not been accepted on real hardware yet. [Glossa](docs/glossa.md) has the same limit. See the [roadmap](docs/roadmap.md) and the [design decisions](docs/adr/README.md).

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

The tool (Interpres, Glossa and the CLI) is GPL-3.0 or later. The libraries to integrate it (decoders and client) are MIT or Apache-2.0, at your choice. What goes inside the kernel is GPL-2.0. The specification of the session format is CC-BY-4.0, and the sample data is CC0.

| Directory | Content | License |
|---|---|---|
| `crates/interpres`, `crates/glossa`, `crates/cli` | Daemon, app and CLI | GPL-3.0-or-later |
| `crates/interpres-common`, `crates/testing` | What the programs and the tests share | GPL-3.0-or-later |
| `crates/interpres-decoders`, `crates/interpres-client` | Decoders and D-Bus client | MIT OR Apache-2.0 |
| `kernel/` | Kernel modules and patches | GPL-2.0-only; new drivers and device tree overlays, GPL-2.0-only OR MIT |
| `packaging/` | System integration and package recipes | GPL-3.0-or-later, or that of the target repository |
| `tests/` | Tests | GPL-3.0-or-later |
| `tests/data/` | Sample traffic and sessions | CC0-1.0 |
| `docs/session-format/` | Specification of the session format | CC-BY-4.0 |
| The rest of `docs/`, `openspec/`, root documents | Documentation | Not decided; no license granted yet |

Each file states its license in an SPDX header or in `REUSE.toml`. Full texts are in `LICENSES/`. To contribute, read [CONTRIBUTING.md](CONTRIBUTING.md).
