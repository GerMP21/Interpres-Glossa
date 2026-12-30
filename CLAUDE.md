# Interpres and Glossa

Guidance for Claude Code in this repository. If a request contradicts a decision or safety rule below, say so before acting.

## Language

Write everything in English: replies, code, comments, commits, documentation and OpenSpec artifacts. Exceptions:

- Glossa's interface ships in English and Spanish through gettext.
- `README-ES.md` is `README.md` in Spanish. Change both together.
- Session file names fixed by the PRD keep their Spanish names: `sesion.toml`, `transacciones.jsonl`, `escrituras.log`, `captura-N.sr`, `memoria-N.bin`, `trafico-N.btsnoop`.

## What this is

A protocol tool for specialized technicians. A Linux phone or laptop talks to I2C, SPI, UART, GPIO, PWM, CAN, Modbus, infrared, 1-Wire, BLE and network devices through kernel drivers and USB bridges. It needs no board of ours. The only microcontroller board that it accepts is a Raspberry Pi Pico with the firmware Pico USB I/O Board (ADR [0017](docs/adr/0017-one-microcontroller-board-is-a-bridge.md)). The manual proposes it as the main way to get started, and always says that it is experimental until the bench accepts it.

- **Interpres**: Rust daemon and sole owner of the hardware. It enforces every safety rule.
- **Glossa**: GTK4 and libadwaita app, the main way to use the product.
- **CLI**: Bus Pirate style syntax, for terminals, SSH and tests. Provisional name: `interpres-cli`.

The first user is Germán, who will use it for paid diagnostic work. Results must be good enough to sign in front of a client.

## Current state

- Stages 0 (`pc-001` to `pc-016`), 1 (`pc-101` to `pc-111`), 2 (`pc-201` to `pc-217`), 3 (`pc-301` to `pc-309`), 5 (`pc-501` to `pc-507`) and 9 (`pc-900` to `pc-907`) are implemented as far as possible without hardware, and match the PDFs of 2026-12-23. So is `pc-508` (radio spectrum), which was also measured with one real receiver, and `pc-509` (radio sensors), `pc-510` (Modbus TCP), `pc-511` (more chips) and `pc-512` (loops of 4 to 20 mA), which have only seen simulated devices, `pc-513` (LoRa sensors), which was built with a simulated board by Germán's decision and has never seen a real one, and `pc-514`, whose facts of each bridge have not been checked with a real one, and `pc-515` (Raspberry Pi Pico), `pc-516` (edges of GPIO lines), `pc-517` (analyzer of the Pico), `pc-518` (1-Wire) and `pc-519` (PWM), which were tested in the VM with an emulator of the board and never with a real one. **Next: the bench**, and stage 4 when the phone arrives. Of stage 4, what needs no phone is done: the guide of the first day, the kernel options, the Alpine packages and infrared, which was only tried against the kernel's loopback. Of stage 6, the lists and templates in `docs/field/`. `docs/requirements.md` has the evidence for each P0 and P1 requirement. `openspec/changes/pc-905-pc-release-candidate/status.md` says what is missing for the candidate.
- **Nothing has been accepted on real hardware.** Tests use fake buses and pseudoterminals. Unticked tasks in `pc-010`, `pc-012`, `pc-016`, `pc-111`, `pc-212`, `pc-216`, `pc-302` to `pc-306`, `pc-308`, `pc-501`, `pc-505`, `pc-506`, `pc-507`, `pc-508`, `pc-509`, `pc-510`, `pc-511`, `pc-512`, `pc-513`, `pc-514`, `pc-515`, `pc-516`, `pc-517`, `pc-518`, `pc-519`, `pc-217`, `pc-900`, `pc-901` and `pc-903` to `pc-906` need the bench or Germán; see `tests/bench/README.md`.
- The facts of each bridge (ADC, voltages, serial errors, clock, needed driver and firmware) go in the table of `crates/interpres/src/bridges.rs`, with their source in `crates/SOURCES.md`. Without a source they are "not known", never a guess.
- New flags add a Cargo feature in `crates/interpres/src/flags.rs`. The D-Bus API is in `docs/api.md`.
- Commands and paths marked *(planned)* do not exist until their change is implemented. Check before relying on them.
- Use `openspec list` for live progress.

## Sources of truth

1. Germán's latest instruction.
2. This file.
3. `openspec/changes/<name>/` for planned work, `openspec/specs/` for the behavior of completed changes and `openspec/changes/archive/` for their plans.
4. `docs/roadmap.md` for order, hardware, departures from the PRD, open decisions and questions for a lawyer.
5. The Spanish PDFs in `docs/pdfs/`, which are not in Git: the PRD (requirement IDs such as RF-10, SEG-11, CU-02), the MVP specification, the technical research and the licensing document. Read them with `pdftotext -layout`.

## Safety rules

These hold in every change. Do not weaken them, even temporarily or for a test.

1. **Never transmit on CAN, J1939 or ISOBUS.** The transmit code must not exist in the MVP, and the controller must also be confirmed in listen-only mode. Reject adapters that do not announce it.
2. **Modbus never writes.** Only functions 01 to 04 can be built. Active reading transmits requests, so it needs explicit confirmation. On a serial line it also needs prior listening, and passive listening is the default. Over the network, where nothing can be listened to, each address, port and unit is confirmed (ADR [0015](docs/adr/0015-modbus-tcp-asks-instead-of-listening.md)).
3. **Never touch internal buses** of the PC or phone. This laptop has eight internal I2C buses (i801 SMBus, Synopsys, i915). Do not run `i2cdetect`, `i2cget`, `i2cset` or similar on them, even to debug.
4. **Every bus write goes through the single authorization point**, with a declared voltage when it drives a circuit, and is recorded before it happens. If it cannot be recorded, it is not done.
5. **Never retry a write automatically.** After a timeout, report the outcome as unknown.
6. **The daemon never runs as root.** Its only capability is `CAP_NET_ADMIN`. The reader of Bluetooth traffic is another program, with only `CAP_NET_RAW`.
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
- Kernel interfaces only: i2c-dev, spidev, gpiochip v2, `/dev/pwmchipN`, IIO, SocketCAN, tty, LIRC, 1-Wire through netlink, never with its command to search, which leaves the USB of the computer blocked (ADR [0018](docs/adr/0018-1-wire-goes-through-netlink.md)) and BlueZ, and NetworkManager for WiFi. There are two declared exceptions: the logic analyzer, which sigrok drives over USB, and the RTL-SDR radio receiver, which `rtl_power` and `rtl_433` drive (ADR [0013](docs/adr/0013-a-radio-receiver-is-the-second-exception-to-kernel-access.md) and [0014](docs/adr/0014-rtl-433-reads-the-sensors-of-the-radio-receiver.md)). It only receives, and nothing may ever power its antenna.
- One thread per open bus. Every operation has a timeout, and a stuck bus becomes `degraded` without blocking the others.
- Protocol logic is pure and lives in `interpres-decoders`, so live traffic and recordings use the same code.
- Session files are the source of truth. Indexes must be rebuildable from them.
- Flags in `/etc/interpres/flags.toml`. Off by default at release: `can_listen`, `modbus_read`, `ch347`, `pico`, `net_api`, `ble_capture`, `ir`, `radio_spectrum`, `radio_sensors`, `lora_sensors`.

### Layout

| Path | Content | License |
|---|---|---|
| `crates/interpres` | Daemon | MIT OR Apache-2.0 |
| `crates/interpres-client` | API types and client library | MIT OR Apache-2.0 |
| `crates/interpres-decoders` | Decoders, no I/O. `SOURCES.md` has the document behind each one. | MIT OR Apache-2.0 |
| `crates/interpres-common` | Session files, reports, syntax and scripts, for the daemon and both clients | MIT OR Apache-2.0 |
| `crates/ble-capture` | Reader of Bluetooth traffic: another program, with only `CAP_NET_RAW`. The daemon asks it through a socket. | MIT OR Apache-2.0 |
| `crates/glossa` | GTK app, outside `default-members` | MIT OR Apache-2.0 |
| `crates/cli` | CLI | MIT OR Apache-2.0 |
| `crates/testing` | Fakes for the tests: D-Bus, polkit, sysfs | MIT OR Apache-2.0 |
| `kernel/` | CH347 module and patches. Its scripts state their own license. | GPL-2.0-only |
| `helpers/lora-reader` | Reader of the Meshtastic boards: another program, outside the workspace, with its own `Cargo.lock` | GPL-3.0-only |
| `packaging/` | systemd, OpenRC, udev, polkit, D-Bus, PKGBUILD, APKBUILD | MIT OR Apache-2.0, or that of the target repository |
| `docs/session-format/` | Published format of the sessions. A test fails if the program writes a field that it does not define. | CC-BY-4.0 |
| `tests/data` | Samples: sessions and traffic with known results | CC0-1.0 |
| `tests/session-format` | Reader written only from the published format | MIT OR Apache-2.0 |
| `tests/docker` | Isolated container tests | MIT OR Apache-2.0 |
| `docs/`, `book.toml` | The manual, made by mdBook, and the source of the GitHub wiki, which is never edited by hand. `docs/reference` is generated from the code: never edit it. | MIT OR Apache-2.0 |
| `tests/bench` | Guided hardware tests and measurements | MIT OR Apache-2.0 |
| `tests/vm` | Kernel, systemd, udev and BlueZ tests, in a disposable VM | MIT OR Apache-2.0 |

### Main libraries

`zbus`, `zbus_polkit`, `tokio`, `i2cdev`, `spidev`, `gpiocdev`, `rustix` (serial ports), `socketcan` with `nix`, `tar`, `zstd`, `sha2`, `tokio-tungstenite` with `tokio-rustls` and `rcgen` (remote access), `qrcodegen`, `gtk4`, `libadwaita`. Check current documentation before using an API; versions in the research date from 2026-12-23. Keep young crates behind our own interfaces.

## Licensing

Decided by Germán on 2026-12-24 ([ADR 0012](docs/adr/0012-our-code-is-permissive.md)). `pc-217` applied it.

| Part | License |
|---|---|
| Everything that we wrote, except the rows below | MIT OR Apache-2.0 |
| `kernel/`, everything loaded into the kernel | GPL-2.0-only; new drivers of our own can add OR MIT |
| `helpers/lora-reader`, a separate program (ADR [0016](docs/adr/0016-the-lora-reader-is-a-separate-gpl-program.md)) | GPL-3.0-only |
| `docs/session-format/` | CC-BY-4.0 |
| `tests/data/` | CC0-1.0 |

- **Never copy, translate or port code** from sigrok, Wireshark, flashrom, BlueZ, the kernel or any other GPL or LGPL project into `crates/`, `tests/` or `packaging/`.
- **Write decoders only from specifications.** Never read the code of sigrok or Wireshark for them. `SOURCES.md` in the decoders and in `crates/` says where everything comes from; add to it in the same change.
- No dependency can be only under the GPL, the LGPL or the AGPL. `just deny` checks it.
- sigrok (`sigrok-cli`), rtl-sdr (`rtl_test`, `rtl_power`) and `rtl_433` only run as separate programs, through arguments and pipes. Never link them, include them or run the decoders of sigrok inside our processes. `just separation` checks it.
- `interpres-decoders` and `interpres-client` depend on no other crate of the workspace. `just separation` checks it.
- `helpers/lora-reader` is outside the workspace, and the daemon only speaks to it through pipes. Never copy from `helpers/` to the rest, not even to the tests.
- What the kernel and user space both need is written outside `kernel/`. Never copy from `kernel/` to the rest.
- Every file starts with an SPDX header, and `reuse lint` must pass.
- Contributions use the DCO (`Signed-off-by`), without a CLA.
- "Bus Pirate" is someone else's trademark: cite it as a reference, never use it in a product name.

## This computer

CachyOS laptop, i5-8250U (4 cores), 15 GB RAM, Intel UHD 620, niri on Wayland. Facts checked on 2026-12-23:

- **Go easy on this machine.** On 2026-12-23 a heavy container build exhausted memory and the system killed Germán's editor. Run one heavy command at a time, never in parallel; keep one cargo job and the container limits; check `free -m` first and wait if less than 3 GB is available. Leave GTK builds from scratch and the CI image to GitHub.
- Kernel 7.3.9 was built with clang and ThinLTO, so external modules need `LLVM=1`. LTS 6.18.68 is also installed, was built with GCC and rejects `LLVM=1`. Modules must build for both: `kernel/ch347/check-build`.
- The kernel has every MVP driver except CH347 SPI, I2C and GPIO.
- VMs run only through `tests/vm/run`, one at a time, with 1 GB and 2 CPUs, at least 3 GB of memory available and no build running. Germán allowed them on 2026-12-25. Never load test modules on this system as a substitute.
- Local integration tests run in unprivileged Docker containers, which share this kernel and cannot simulate buses with kernel modules.
- No graphical polkit agent was seen running; use the CLI's text agent or start one.
- No USB bridge was connected. Ask Germán before assuming that hardware exists.
- Do not install packages, load kernel modules or change system configuration without asking.

## Commands

```bash
just check                 # fmt, reuse, docs, session format, deny, audit, clippy, tests, separation; includes Glossa
cargo build                # daemon, CLI and libraries, without GTK
cargo build -p glossa      # graphical app
just screenshots           # compare every screen of Glossa with its reference picture
just lora-reader           # format, licenses, clippy and tests of helpers/lora-reader; part of just check
just docker-test           # daemon, CLI and library tests in an isolated container
just manual                # the manual in target/manual
just wiki                  # the GitHub wiki in target/wiki, made from docs/; sends nothing
just reference             # write docs/reference again, after changing a command or the API
just packages              # Arch packages in target/packages, in a clean container; add --without-glossa to skip GTK
just alpine-packages       # Alpine packages in target/alpine; --without-glossa skips GTK
just glossa-arm            # Glossa for aarch64, opened with QEMU; about 10 minutes the first time
just alpine-package-test   # the same tests for them, in a VM with Alpine and OpenRC
just dkms-test             # the CH347 module with the real DKMS, in a VM; about 13 minutes for a kernel
just package-test          # install, upgrade and remove them in a disposable VM
just phone-test            # daemon, CLI and libraries for aarch64 with musl
just library-test          # what would be published of the two libraries; sends nothing
just vm-test               # the kernel's own interfaces, in a disposable VM; never while something compiles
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
6. Always update the wiki. In the same change, update every page of `docs/` that it affects, among them `what-it-can-do.md`, `what-it-cannot-do.md` and `what-was-tested.md` in `docs/guide`, and both READMEs if they mention it. Then run `just wiki` and look at the result. Never edit the wiki by hand. Germán publishes it: give them the commands, and do not send it.
7. Finish with `just check` and, if integration is affected, `just docker-test`, and `just vm-test` if a kernel call, a unit or a rule changed. Archive only when every task is done.

A fake bus does not prove that a kernel call is correct: `tests/vm` checks those. A simulated test does not replace a bench acceptance (`pc-016`, `pc-111`, `pc-212`, `pc-903`).

## MVP changes, in order

The prefix says where the work is done: `pc-` this computer, `op6-` the phone, `field-` real machines. The hundreds digit is the PRD milestone. Dependencies are in `docs/roadmap.md`. `op6-401` and `op6-402` start as soon as the phone arrives, without waiting for the PC release.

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

**Stage 2: Glossa and licenses (PRD M2)**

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
40. `pc-213-mixed-licensing`: Permissive decoders and client library; sample data; DCO
41. `pc-214-session-format`: Complete session metadata and published format
42. `pc-215-glossa-settings`: Flags, usual voltage and renderer (screen 13)
43. `pc-216-usb-power-warning`: Warning when the kernel reports overcurrent (SEG-20)
44. `pc-217-permissive-licensing`: MIT OR Apache-2.0 for everything that we wrote

**Stage 3: SPI and logic analyzer (PRD M3)**

45. `pc-301-spi-core`: SPI engine and simulator
46. `pc-302-ch341a-spi`: Optional second SPI path with an in-kernel driver
47. `pc-303-ch347-dkms`: Reviewed CH347 module for the installed kernels
48. `pc-304-ch347-bridge`: Experimental CH347 support behind a flag
49. `pc-305-spi-flash-dump`: Read-only, verified flash dumps (CU-03)
50. `pc-306-logic-capture`: FX2 captures in `.sr`
51. `pc-307-logic-decode`: I2C, SPI and UART decoding over captures
52. `pc-308-glossa-spi-flash`: Guided flash copy
53. `pc-309-glossa-waveform`: Waveform, annotations and cursors

**Stage 5: Radios and network on the PC (PRD M5)**

54. `pc-501-ble-gatt`: BLE scan, read and subscribe
55. `pc-502-wifi-status`: WiFi networks and signal
56. `pc-503-udp-tcp`: UDP and TCP messages
57. `pc-504-net-api-readonly`: Read-only network API (PRU-24, rest of PRU-21)
58. `pc-505-remote-assist`: Remote viewing (CU-11)
59. `pc-506-glossa-ble-net`: BLE, WiFi and network screens (CU-08, CU-09)
60. `pc-507-ble-traffic-capture`: Traffic of one BLE device as btsnoop, through a separate helper

**Stage 9: PC release**

61. `pc-900-vm-kernel-tests`: Kernel interface tests in a disposable VM, postponed from earlier changes
62. `pc-901-arch-packages`: Arch packages and hardened service
63. `pc-902-aarch64-musl-build`: aarch64 musl build and phone handoff
64. `pc-903-bench-measurements`: Measured speeds, 1,000 transactions per bridge
65. `pc-904-user-docs`: Manuals, references and machinery safety guide
66. `pc-905-pc-release-candidate`: Signed `0.1.0-rc.1` candidate for PC
67. `pc-906-library-publication`: Decoders and client library ready for crates.io
68. `pc-907-wiki`: Overview pages in `docs/guide`, and the GitHub wiki made from the manual

**Stage 4: The phone (PRD M4)**

69. `op6-401-first-day`: Whether the phone can be the tool: Nura, USB host, BLE, NFC
70. `op6-402-kernel-options`: Own kernel with the missing options, and a request to Nura only if Germán writes it
71. `op6-403-ch347-phone-module`: CH347 module for the phone
72. `op6-404-alpine-packages`: Alpine packages, systemd and OpenRC, internal buses out of reach
73. `op6-405-glossa-on-phone`: Fluidity, touch and battery, measured
74. `op6-406-nfc-read`: Optional (P2): read NFC tags
75. `op6-407-infrared`: Optional (P2): record and send infrared codes
76. `op6-408-m4-acceptance`: Complete bench and CU-01 to CU-12 on the phone

**Stage 6: Machinery in the field and version 0.1 (PRD M6)**

77. `field-601-isolated-adapter`: Accepted isolated adapters for CAN and RS-485
78. `field-602-machine-recording`: Real machine traffic, completely accounted for
79. `field-603-modbus-equipment`: Real Modbus equipment, listened to and read
80. `field-604-first-client-work`: A paid job with the phone, and a technician guided remotely
81. `field-605-release-0-1`: M6 accepted and version 0.1

**After the MVP**

82. `pc-508-radio-spectrum`: Spectrum with an RTL-SDR, which only receives
83. `pc-509-radio-sensors`: Known sensors of 433 and 915 MHz through `rtl_433`, saving only the chosen ones
84. `pc-510-modbus-tcp-read`: Modbus TCP with functions 01 to 04, confirmed for each device
85. `pc-511-more-chip-profiles`: INA219, ADS1115, SHT31 and DS3231 profiles
86. `pc-512-current-loop`: Sensors of 4 to 20 mA, with the state of the loop
87. `pc-513-lora-sensors`: Telemetry of Meshtastic nodes, through a Heltec V3
88. `pc-514-bridge-facts`: ADC, voltages, serial errors and lines by the facts of each bridge
89. `pc-515-pico-bridge`: Raspberry Pi Pico as an experimental bridge, with its decision record
90. `pc-516-gpio-edges`: Edges with every loss counted (RF-13)
91. `pc-517-pico-logic-analyzer`: Analyzer of the Pico, with triggers
92. `pc-518-one-wire`: DS18B20 thermometers, without the driver of Linux that repeats
93. `pc-519-pwm-output`: Signals that stop with their client

## Decisions

**Made by Germán (December 22 to 24):** Rust daemon; GTK4 and libadwaita app; MIT OR Apache-2.0 for everything that we wrote (it replaces the mixed license), DCO without CLA; development on this PC first, then OnePlus 6 with Nura; MCP2221, CP2112, CH347 (experimental) and USB-CAN bridges; FT232H later; `.sr` only for the logic analyzer, candump for CAN and JSON Lines for bridges; logic analyzer as the declared exception, and an RTL-SDR as the second one since December 26; for Modbus TCP (`pc-510`), a confirmation for each device instead of listening first; Meshtastic on the LoRa board (`pc-513`), with a reader of ours under GPL-3.0-only as a separate program, accepted on December 27; machinery is listen-only; active Modbus reading with functions 01 to 04, after listening and explicit confirmation; reports, scripts and session files in the crate `interpres-common`; both libraries on crates.io only when they approve it; BLE traffic capture; all project writing in English.

**Still open:** CH341A, remote assistance scope, phone hub, field adapter and test machines. The proposals use defaults listed in `docs/roadmap.md`; confirm each before the change that needs it.

**The repository is public** since 2026-12-25, by Germán's decision: never put private data, client data or the PDFs in it. **Do not publish** packages, libraries or releases until Germán approves.

## Not in the MVP

Writing to machinery, internal phone buses, FT232H for I2C or SPI, Android, iPhone, Droidian, I2S, Profibus DP, Sub-GHz, LoRa other than Meshtastic nodes, microcontroller boards other than the Pico of ADR 0017, cloud, accounts and payments. QSPI, JTAG/SWD, CAN FD, OBD-II, LIN, DMX512 and SDI-12 come later.
