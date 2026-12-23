# Interpres and Glossa

A protocol tool for technicians on Linux phones and laptops. It works with I2C, SPI, UART, GPIO, CAN, Modbus, BLE and network devices through kernel drivers and USB bridges.

- **Interpres**: the daemon, sole owner of the hardware.
- **Glossa**: the GTK4 and libadwaita app.
- **CLI**: a command-line client of the same daemon.

This project is at an early stage. The daemon and the [CLI](docs/cli.md) work with simulated devices and have not been accepted on real hardware yet. [Glossa](docs/glossa.md) has the same limit. See the [roadmap](docs/roadmap-pc.md) and the [design decisions](docs/adr/README.md).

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

The line between the two licenses is the edge of the kernel.

| Directory | Content | License |
|---|---|---|
| `crates/` | Daemon, app, CLI and libraries | GPL-3.0-or-later |
| `kernel/` | Kernel modules and patches | GPL-2.0-only |
| `kernel/`, device tree overlays | Device tree | GPL-2.0-only OR MIT |
| `packaging/` | System integration and package recipes | GPL-3.0-or-later, or that of the target repository |
| `tests/` | Integration tests | GPL-3.0-or-later |
| `docs/`, `openspec/`, root documents | Documentation | Not decided; no license granted yet |

Each file states its license in an SPDX header or in `REUSE.toml`. Full texts are in `LICENSES/`.
