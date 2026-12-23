# Interpres and Glossa

Guidance for Claude Code in this repository. If a request contradicts a decision or safety rule below, say so before acting.

## Language

Write everything in English: replies, code, comments, commits, documentation and OpenSpec artifacts. Exceptions:

- Glossa's interface ships in English and Spanish through gettext.
- Session file names fixed by the PRD keep their Spanish names: `sesion.toml`, `transacciones.jsonl`, `escrituras.log`, `captura-N.sr`, `memoria-N.bin`.

## What this is

A protocol tool for specialized technicians. A Linux phone or laptop talks to I2C, SPI, UART, GPIO, CAN, Modbus, BLE and network devices through kernel drivers and USB bridges, with no custom microcontroller board.

- **Interpres**: Rust daemon and sole owner of the hardware. It enforces every safety rule.
- **Glossa**: GTK4 and libadwaita app, the main way to use the product.
- **CLI**: Bus Pirate style syntax, for terminals, SSH and tests. Provisional name: `interpres-cli`.

The first user is Germán, who will use it for paid diagnostic work. Results must be good enough to sign in front of a client.

## Current state

- Stages 0 (`pc-001` to `pc-016`), 1 (`pc-101` to `pc-111`) and 2 (`pc-201` to `pc-212`) are implemented as far as possible without hardware.
- **Nothing has been accepted on real hardware.** Tests use fake buses and pseudoterminals. Unticked tasks in `pc-010`, `pc-012`, `pc-016`, `pc-111` and `pc-212` need the bench or Germán; see `tests/bench/README.md`.
- `tests/vm/` holds an unfinished draft for `pc-900`.
- New flags add a Cargo feature in `crates/interpres/src/flags.rs`. The D-Bus API is in `docs/api.md`.
- Commands and paths marked *(planned)* do not exist until their change is implemented. Check before relying on them.
- Use `openspec list` for live progress.

## Sources of truth

1. Germán's latest instruction.
2. This file.
3. `openspec/changes/<name>/` for planned work and `openspec/specs/` for implemented behavior.
4. `docs/roadmap-pc.md` for order, hardware, departures from the PRD and open decisions.
5. The Spanish PDFs in `docs/pdfs/`, which are not in Git: the PRD (requirement IDs such as RF-10, SEG-11, CU-02), the MVP specification and the technical research. Read them with `pdftotext -layout`.

## Safety rules

These hold in every change. Do not weaken them, even temporarily or for a test.

1. **Never transmit on CAN, J1939 or ISOBUS.** The transmit code must not exist in the MVP, and the controller must also be confirmed in listen-only mode. Reject adapters that do not announce it.
2. **Modbus never writes.** Only functions 01 to 04 can be built. Active reading transmits requests, so it needs prior listening and explicit confirmation; passive listening is the default.
3. **Never touch internal buses** of the PC or phone. This laptop has eight internal I2C buses (i801 SMBus, Synopsys, i915). Do not run `i2cdetect`, `i2cget`, `i2cset` or similar on them, even to debug.
4. **Every bus write goes through the single authorization point**, with a declared voltage when it drives a circuit, and is recorded before it happens. If it cannot be recorded, it is not done.
5. **Never retry a write automatically.** After a timeout, report the outcome as unknown.
6. **The daemon never runs as root.** Its only capability is `CAP_NET_ADMIN`.
7. **The network API is off by default, token-protected and read-only.** No telemetry or unrequested connections.
8. **SPI flash is read-only:** no erase or program operations.
9. **Simulated devices exist only behind the `sim` feature**, which release builds must reject.
10. **A failed safety test (PRU-20 to PRU-25) blocks the release.** There are no waivers.

## Honesty of results

- Return the kernel's exact error, the bus and what to do about it. Never report success without confirmation.
- Never decode values from incomplete or corrupt data. Mark them instead.
- Count and show every loss.
- Show a speed or accuracy only if the bench measured it; otherwise say `unmeasured`.
- Say "no response observed" rather than claiming that a device is faulty.

## Architecture

```
Glossa ----+
CLI -------+--> Interpres --> kernel drivers --> USB bridges, radios
network ---+    (sole owner)
```

- **Control:** D-Bus system bus through zbus. **Live data:** Unix socket passed by descriptor. **Remote:** JSON-RPC over WebSocket, read-only.
- Clients never open a hardware node.
- Kernel interfaces only: i2c-dev, spidev, gpiochip v2, IIO, SocketCAN, tty and BlueZ. The one declared exception is the logic analyzer, which sigrok drives over USB.
- One thread per open bus. Every operation has a timeout, and a stuck bus becomes `degraded` without blocking the others.
- Protocol logic is pure and lives in `interpres-proto`, so live traffic and recordings use the same code.
- Session files are the source of truth. Indexes must be rebuildable from them.
- Flags in `/etc/interpres/flags.toml`. Off by default at release: `can_listen`, `modbus_read`, `ch347`, `net_api`.

### Layout

| Path | Content | License |
|---|---|---|
| `crates/interpres` | Daemon | GPL-3.0-or-later |
| `crates/interpres-api` | API types, client library, session files, reports, running scripts | GPL-3.0-or-later |
| `crates/interpres-proto` | Parsers and decoders, no I/O | GPL-3.0-or-later |
| `crates/glossa` | GTK app, outside `default-members` | GPL-3.0-or-later |
| `crates/cli` | CLI | GPL-3.0-or-later |
| `crates/testing` | Fakes for the tests: D-Bus, polkit, sysfs | GPL-3.0-or-later |
| `kernel/` | CH347 module and patches | GPL-2.0-only |
| `packaging/` | systemd, udev, polkit, D-Bus, PKGBUILD | That of the target repository |
| `tests/docker` | Isolated container tests | GPL-3.0-or-later |
| `tests/bench` | Guided hardware tests, and traffic with known results | GPL-3.0-or-later |
| `tests/vm` *(draft)* | Kernel interface tests | GPL-3.0-or-later |

### Main libraries

`zbus`, `zbus_polkit`, `tokio`, `i2cdev`, `spidev`, `gpiocdev`, `rustix` (serial ports), `socketcan` with `nix`, `tar`, `zstd`, `sha2`, `bluer`, `axum`, `jsonrpsee`, `gtk4`, `libadwaita`. Check current documentation before using an API; versions in the research date from 2026-12-23. Keep young crates behind our own interfaces.

## Licensing

- Everything loaded into the kernel is GPL-2.0-only. Everything in user space is GPL-3.0-or-later.
- Never copy code across that line in either direction.
- Every file starts with an SPDX header, and `reuse lint` must pass.
- Do not add GPL-3.0-only or GPL-2.0-only dependencies to user space.
- "Bus Pirate" is someone else's trademark: cite it as a reference, never use it in a product name.

## This computer

CachyOS laptop, i5-8250U (4 cores), 15 GB RAM, Intel UHD 620, niri on Wayland. Facts checked on 2026-12-23:

- **Go easy on this machine.** On 2026-12-23 a heavy container build exhausted memory and the system killed Germán's editor. Run one heavy command at a time, never in parallel; keep one cargo job and the container limits; check `free -m` first and wait if less than 3 GB is available. Leave GTK builds from scratch and the CI image to GitHub.
- Kernel 7.3.9 was built with clang and ThinLTO, so external modules need `LLVM=1`. LTS 6.18.68 is also installed, and modules must build for both.
- The kernel has every MVP driver except CH347 SPI, I2C and GPIO.
- **Do not run VMs** (QEMU, `tests/vm/run`). Germán left them for near the end (`pc-900`); ask before the first run. Never load test modules on this system as a substitute.
- Local integration tests run in unprivileged Docker containers, which share this kernel and cannot simulate buses with kernel modules.
- No graphical polkit agent was seen running; use the CLI's text agent or start one.
- No USB bridge was connected. Ask Germán before assuming that hardware exists.
- Do not install packages, load kernel modules or change system configuration without asking.

## Commands

```bash
just check                 # fmt, reuse, deny, audit, clippy, tests; includes Glossa
cargo build                # daemon, CLI and libraries, without GTK
cargo build -p glossa      # graphical app
just screenshots           # compare every screen of Glossa with its reference picture
just docker-test           # daemon, CLI and library tests in an isolated container
just vm-test               # (planned, pc-900) kernel interface tests; do not run yet
```

The first `just check` compiles GTK and takes several minutes; later runs take seconds. Offline, use `AUDIT_FLAGS=--no-fetch just check`. Do not share `target/` with another copy of the repository: stale test binaries from one leak into the other.

## Working with OpenSpec

```bash
openspec list
openspec show <change>
openspec status --change <change>
openspec validate <change> --type change --strict
```

1. Implement one change at a time, in the order below, and only when Germán asks.
2. Before starting, read its four artifacts, check that its dependencies are complete and review the open decisions.
3. Reread later proposals against what was learned. If reality differs, update the artifacts before the code.
4. Tick a task only after running the verification it names. If it needs hardware that is missing, leave it unticked and say so.
5. Changes marked `skip_specs: true` have no spec on purpose.
6. Finish with `just check` and, if integration is affected, `just docker-test`. Archive only when every task is done.

A fake bus does not prove that a kernel call is correct: those checks are listed in `pc-900`. A simulated test does not replace a bench acceptance (`pc-016`, `pc-111`, `pc-212`, `pc-903`).

## MVP changes, in order

`pc-` is this computer; the hundreds digit is the PRD milestone. Dependencies are in `docs/roadmap-pc.md`. The phone (`op6-4xx`) and field (`campo-6xx`) stages have no proposals yet.

**Stage 0: Foundation and bench bridges (PRD M0)**

1. `pc-001-workspace-licensing`: Git, Rust workspace, SPDX and license checks, `just check`
2. `pc-002-docker-test-harness`: Integration tests in Docker, plus CI definition
3. `pc-003-daemon-dbus-skeleton`: Unprivileged daemon, D-Bus API, versions, capabilities, flags
4. `pc-004-cli-oneshot`: One-shot CLI, `--json`, exit codes
5. `pc-005-udev-bridge-allowlist`: Access only to known USB bridges (PRU-23)
6. `pc-006-bridge-hotplug`: Hotplug, bridge identity and declared limits
7. `pc-007-bus-lease-errors`: Exclusive access, timeouts, exact errors
8. `pc-008-session-core`: Automatic sessions, transactions, losses, crash recovery
9. `pc-009-i2c-read`: I2C scan and register reads
10. `pc-010-write-guard`: polkit, target voltage, write log
11. `pc-011-i2c-write`: Authorized I2C writes and EEPROM warning
12. `pc-012-gpio-lines`: GPIO read, write and edges
13. `pc-013-adc-iio`: MCP2221 ADC in volts
14. `pc-014-cli-buspirate-syntax`: Interactive `[0x50 0x00 r:8]` syntax
15. `pc-015-chip-profiles`: BME280 values with units
16. `pc-016-m0-bench-acceptance`: M0 accepted on real hardware

**Stage 1: Serial, CAN and Modbus (PRD M1)**

17. `pc-101-stream-channel`: High-rate live data with loss counters
18. `pc-102-uart-terminal`: UART and RS-232
19. `pc-103-uart-autobaud`: Passive speed detection
20. `pc-104-can-listen-only`: CAN with two no-transmit barriers
21. `pc-105-can-log-stats`: candump recording, filters, statistics
22. `pc-106-j1939-decode`: PGN, SPN, DM1 and user tables
23. `pc-107-isobus-nodes`: Who is on the ISOBUS and who does not answer
24. `pc-108-modbus-sniff`: Passive Modbus RTU listening
25. `pc-109-modbus-active-read`: Guarded Modbus reads that transmit requests
26. `pc-110-session-export`: Single verifiable session file
27. `pc-111-m1-safety-acceptance`: M1 accepted; electrical proof of listen-only

**Stage 2: Glossa (PRD M2)**

28. `pc-201-glossa-shell`: Adaptive window, connection, errors, translations
29. `pc-202-glossa-devices`: Home and protocol selector (CU-01)
30. `pc-203-glossa-live-log`: Smooth, bounded live log
31. `pc-204-glossa-i2c`: I2C map, console and profiles (CU-02)
32. `pc-205-glossa-gpio-adc`: GPIO and ADC (CU-05)
33. `pc-206-glossa-uart`: Serial terminal (CU-04)
34. `pc-207-glossa-can-j1939`: CAN, faults and ISOBUS nodes (CU-06)
35. `pc-208-glossa-modbus`: Listening and reading, clearly separated (CU-07)
36. `pc-209-glossa-sessions`: Search, detail and export (CU-10)
37. `pc-210-session-report`: Readable client report
38. `pc-211-command-scripts`: Repeatable sequences and equivalent CLI command
39. `pc-212-glossa-m2-acceptance`: Accessibility, visual tests, M2 accepted

**Stage 3: SPI and logic analyzer (PRD M3)**

40. `pc-301-spi-core`: SPI engine and simulator
41. `pc-302-ch341a-spi`: Optional second SPI path with an in-kernel driver
42. `pc-303-ch347-dkms`: Reviewed CH347 module for the installed kernels
43. `pc-304-ch347-bridge`: Experimental CH347 support behind a flag
44. `pc-305-spi-flash-dump`: Read-only, verified flash dumps (CU-03)
45. `pc-306-logic-capture`: FX2 captures in `.sr`
46. `pc-307-logic-decode`: I2C, SPI and UART decoding over captures
47. `pc-308-glossa-spi-flash`: Guided flash copy
48. `pc-309-glossa-waveform`: Waveform, annotations and cursors

**Stage 5: Radios and network on the PC (PRD M5)**

49. `pc-501-ble-gatt`: BLE scan, read and subscribe
50. `pc-502-wifi-status`: WiFi networks and signal
51. `pc-503-udp-tcp`: UDP and TCP messages
52. `pc-504-net-api-readonly`: Read-only network API (PRU-24, rest of PRU-21)
53. `pc-505-remote-assist`: Remote viewing (CU-11)
54. `pc-506-glossa-ble-net`: BLE, WiFi and network screens (CU-08, CU-09)

**Stage 9: PC release**

55. `pc-900-vm-kernel-tests`: Kernel interface tests in a disposable VM, postponed from earlier changes
56. `pc-901-arch-packages`: Arch packages and hardened service
57. `pc-902-aarch64-musl-build`: aarch64 musl build and phone handoff
58. `pc-903-bench-measurements`: Measured speeds, 1,000 transactions per bridge
59. `pc-904-user-docs`: Manuals, references and machinery safety guide
60. `pc-905-pc-release-candidate`: Signed `0.1.0-rc.1` candidate for PC

## Decisions

**Made by Germán (December 22 and 23):** Rust daemon; GTK4 and libadwaita app; the two licenses above; development on this PC first, then OnePlus 6 with Nura; MCP2221, CP2112, CH347 (experimental) and USB-CAN bridges; FT232H later; `.sr` only for the logic analyzer, candump for CAN and JSON Lines for bridges; logic analyzer as the declared exception; machinery is listen-only; active Modbus reading with functions 01 to 04, after listening and explicit confirmation; all project writing in English.

**Still open:** CI host, D-Bus name, CLI name, CH341A, BLE traffic capture, remote assistance scope, documentation license, contribution terms and trademark search. The proposals use defaults listed in `docs/roadmap-pc.md`; confirm each before the change that needs it.

**Do not publish** the repository, packages or anything under the names Interpres or Glossa until the trademark search is done and Germán approves.

## Not in the MVP

Writing to machinery, internal phone buses, FT232H for I2C or SPI, Android, iPhone, Droidian, I2S, Profibus DP, Sub-GHz, LoRa, a custom microcontroller board, cloud, accounts and payments. QSPI, 1-Wire, JTAG/SWD, CAN FD, OBD-II, LIN, DMX512, SDI-12, 4-20 mA and Modbus TCP come later.
