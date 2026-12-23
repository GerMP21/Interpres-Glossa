# PC MVP roadmap

This is the implementation order for the CachyOS development PC: 60 atomic OpenSpec changes in six stages. Each has a full plan in `openspec/changes/<name>/`. Check live status with `openspec list`.

## How names work

`pc-` means the work is done on this computer. The hundreds digit is the PRD milestone, so `pc-104` belongs to M1. Two series are reserved for work that needs other equipment and has no proposals yet:

- `op6-4xx`: OnePlus 6 kernel, USB host, Alpine packages and phone bench (M4).
- `campo-6xx`: isolated field adapter, real machines and paid work (M6).

NFC and infrared (P2) are left for the phone stage. PRD version 0.1 needs M0 to M6, so `pc-905` ends in a release candidate, not 0.1.

## Dependency overview

```
pc-0xx --> pc-1xx --> pc-2xx --+
  |           |          ^     |
  |           +--> pc-5xx -----+--> pc-9xx --> PC candidate
  |                            |       |
  +--> pc-3xx -----------------+       +--> op6-4xx --> campo-6xx
```

Numeric order always respects dependencies. Hardware changes can wait while software changes continue, but a milestone is not accepted until its bench change passes.

## Stage 0: Foundation and bench bridges (PRD M0)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 1 | [`pc-001-workspace-licensing`](../openspec/changes/pc-001-workspace-licensing/proposal.md) | Git, Rust workspace, SPDX and license checks, `just check` | none |
| 2 | [`pc-002-docker-test-harness`](../openspec/changes/pc-002-docker-test-harness/proposal.md) | Integration tests in Docker, plus CI definition | pc-001 |
| 3 | [`pc-003-daemon-dbus-skeleton`](../openspec/changes/pc-003-daemon-dbus-skeleton/proposal.md) | Unprivileged daemon, D-Bus API, versions, capabilities, flags | pc-001, pc-002 |
| 4 | [`pc-004-cli-oneshot`](../openspec/changes/pc-004-cli-oneshot/proposal.md) | One-shot CLI, `--json`, exit codes | pc-003 |
| 5 | [`pc-005-udev-bridge-allowlist`](../openspec/changes/pc-005-udev-bridge-allowlist/proposal.md) | Access only to known USB bridges (PRU-23) | pc-003 |
| 6 | [`pc-006-bridge-hotplug`](../openspec/changes/pc-006-bridge-hotplug/proposal.md) | Hotplug, bridge identity and declared limits | pc-004, pc-005 |
| 7 | [`pc-007-bus-lease-errors`](../openspec/changes/pc-007-bus-lease-errors/proposal.md) | Exclusive access, timeouts, exact errors | pc-006 |
| 8 | [`pc-008-session-core`](../openspec/changes/pc-008-session-core/proposal.md) | Automatic sessions, transactions, losses, crash recovery | pc-007 |
| 9 | [`pc-009-i2c-read`](../openspec/changes/pc-009-i2c-read/proposal.md) | I2C scan and register reads | pc-008 |
| 10 | [`pc-010-write-guard`](../openspec/changes/pc-010-write-guard/proposal.md) | polkit, target voltage, write log | pc-008 |
| 11 | [`pc-011-i2c-write`](../openspec/changes/pc-011-i2c-write/proposal.md) | Authorized I2C writes and EEPROM warning | pc-009, pc-010 |
| 12 | [`pc-012-gpio-lines`](../openspec/changes/pc-012-gpio-lines/proposal.md) | GPIO read, write and edges | pc-010 |
| 13 | [`pc-013-adc-iio`](../openspec/changes/pc-013-adc-iio/proposal.md) | MCP2221 ADC in volts | pc-012 |
| 14 | [`pc-014-cli-buspirate-syntax`](../openspec/changes/pc-014-cli-buspirate-syntax/proposal.md) | Interactive `[0x50 0x00 r:8]` syntax | pc-011, pc-012, pc-013 |
| 15 | [`pc-015-chip-profiles`](../openspec/changes/pc-015-chip-profiles/proposal.md) | BME280 values with units | pc-011 |
| 16 | [`pc-016-m0-bench-acceptance`](../openspec/changes/pc-016-m0-bench-acceptance/proposal.md) | M0 accepted on real hardware | pc-001 to pc-015 |

## Stage 1: Serial, CAN and Modbus (PRD M1)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 17 | [`pc-101-stream-channel`](../openspec/changes/pc-101-stream-channel/proposal.md) | High-rate live data with loss counters | pc-008 |
| 18 | [`pc-102-uart-terminal`](../openspec/changes/pc-102-uart-terminal/proposal.md) | UART and RS-232 | pc-010, pc-101 |
| 19 | [`pc-103-uart-autobaud`](../openspec/changes/pc-103-uart-autobaud/proposal.md) | Passive speed detection | pc-102 |
| 20 | [`pc-104-can-listen-only`](../openspec/changes/pc-104-can-listen-only/proposal.md) | CAN with two no-transmit barriers | pc-101 |
| 21 | [`pc-105-can-log-stats`](../openspec/changes/pc-105-can-log-stats/proposal.md) | candump recording, filters, statistics | pc-104 |
| 22 | [`pc-106-j1939-decode`](../openspec/changes/pc-106-j1939-decode/proposal.md) | PGN, SPN, DM1 and user tables | pc-105 |
| 23 | [`pc-107-isobus-nodes`](../openspec/changes/pc-107-isobus-nodes/proposal.md) | Who is on the ISOBUS and who does not answer | pc-106 |
| 24 | [`pc-108-modbus-sniff`](../openspec/changes/pc-108-modbus-sniff/proposal.md) | Passive Modbus RTU listening | pc-102 |
| 25 | [`pc-109-modbus-active-read`](../openspec/changes/pc-109-modbus-active-read/proposal.md) | Guarded Modbus reads that transmit requests | pc-010, pc-108 |
| 26 | [`pc-110-session-export`](../openspec/changes/pc-110-session-export/proposal.md) | Single verifiable session file | pc-105 |
| 27 | [`pc-111-m1-safety-acceptance`](../openspec/changes/pc-111-m1-safety-acceptance/proposal.md) | M1 accepted; electrical proof of listen-only | pc-016, pc-103, pc-107, pc-109, pc-110 |

## Stage 2: Glossa (PRD M2)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 28 | [`pc-201-glossa-shell`](../openspec/changes/pc-201-glossa-shell/proposal.md) | Adaptive window, connection, errors, translations | pc-008 |
| 29 | [`pc-202-glossa-devices`](../openspec/changes/pc-202-glossa-devices/proposal.md) | Home and protocol selector (CU-01) | pc-201, pc-010 |
| 30 | [`pc-203-glossa-live-log`](../openspec/changes/pc-203-glossa-live-log/proposal.md) | Smooth, bounded live log | pc-201, pc-101 |
| 31 | [`pc-204-glossa-i2c`](../openspec/changes/pc-204-glossa-i2c/proposal.md) | I2C map, console and profiles (CU-02) | pc-015, pc-202, pc-203 |
| 32 | [`pc-205-glossa-gpio-adc`](../openspec/changes/pc-205-glossa-gpio-adc/proposal.md) | GPIO and ADC (CU-05) | pc-012, pc-013, pc-204 |
| 33 | [`pc-206-glossa-uart`](../openspec/changes/pc-206-glossa-uart/proposal.md) | Serial terminal (CU-04) | pc-103, pc-203, pc-204 |
| 34 | [`pc-207-glossa-can-j1939`](../openspec/changes/pc-207-glossa-can-j1939/proposal.md) | CAN, faults and ISOBUS nodes (CU-06) | pc-107, pc-203, pc-204 |
| 35 | [`pc-208-glossa-modbus`](../openspec/changes/pc-208-glossa-modbus/proposal.md) | Listening and reading, clearly separated (CU-07) | pc-109, pc-204 |
| 36 | [`pc-209-glossa-sessions`](../openspec/changes/pc-209-glossa-sessions/proposal.md) | Search, detail and export (CU-10) | pc-110, pc-201 |
| 37 | [`pc-210-session-report`](../openspec/changes/pc-210-session-report/proposal.md) | Readable client report | pc-209 |
| 38 | [`pc-211-command-scripts`](../openspec/changes/pc-211-command-scripts/proposal.md) | Repeatable sequences and equivalent CLI command | pc-014, pc-204 |
| 39 | [`pc-212-glossa-m2-acceptance`](../openspec/changes/pc-212-glossa-m2-acceptance/proposal.md) | Accessibility, visual tests, M2 accepted | pc-202 to pc-211 |

## Stage 3: SPI and logic analyzer (PRD M3)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 40 | [`pc-301-spi-core`](../openspec/changes/pc-301-spi-core/proposal.md) | SPI engine and simulator | pc-014 |
| 41 | [`pc-302-ch341a-spi`](../openspec/changes/pc-302-ch341a-spi/proposal.md) | Optional second SPI path with an in-kernel driver | pc-301 |
| 42 | [`pc-303-ch347-dkms`](../openspec/changes/pc-303-ch347-dkms/proposal.md) | Reviewed CH347 module for the installed kernels | pc-001, pc-301 |
| 43 | [`pc-304-ch347-bridge`](../openspec/changes/pc-304-ch347-bridge/proposal.md) | Experimental CH347 support behind a flag | pc-303, pc-009, pc-012, pc-102 |
| 44 | [`pc-305-spi-flash-dump`](../openspec/changes/pc-305-spi-flash-dump/proposal.md) | Read-only, verified flash dumps (CU-03) | pc-301; for hardware acceptance, pc-302 or pc-304 |
| 45 | [`pc-306-logic-capture`](../openspec/changes/pc-306-logic-capture/proposal.md) | FX2 captures in `.sr` | pc-008, pc-005, pc-101 |
| 46 | [`pc-307-logic-decode`](../openspec/changes/pc-307-logic-decode/proposal.md) | I2C, SPI and UART decoding over captures | pc-306 |
| 47 | [`pc-308-glossa-spi-flash`](../openspec/changes/pc-308-glossa-spi-flash/proposal.md) | Guided flash copy | pc-204, pc-305 |
| 48 | [`pc-309-glossa-waveform`](../openspec/changes/pc-309-glossa-waveform/proposal.md) | Waveform, annotations and cursors | pc-307, pc-201 |

## Stage 5: Radios and network on the PC (PRD M5)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 49 | [`pc-501-ble-gatt`](../openspec/changes/pc-501-ble-gatt/proposal.md) | BLE scan, read and subscribe | pc-008, pc-101 |
| 50 | [`pc-502-wifi-status`](../openspec/changes/pc-502-wifi-status/proposal.md) | WiFi networks and signal | pc-008, pc-101 |
| 51 | [`pc-503-udp-tcp`](../openspec/changes/pc-503-udp-tcp/proposal.md) | UDP and TCP messages | pc-010, pc-101 |
| 52 | [`pc-504-net-api-readonly`](../openspec/changes/pc-504-net-api-readonly/proposal.md) | Read-only network API (PRU-24, rest of PRU-21) | pc-101, pc-109, pc-110 |
| 53 | [`pc-505-remote-assist`](../openspec/changes/pc-505-remote-assist/proposal.md) | Remote viewing (CU-11) | pc-504, pc-207, pc-209 |
| 54 | [`pc-506-glossa-ble-net`](../openspec/changes/pc-506-glossa-ble-net/proposal.md) | BLE, WiFi and network screens (CU-08, CU-09) | pc-203, pc-204, pc-501, pc-502, pc-503 |

## Stage 9: PC release

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 55 | [`pc-900-vm-kernel-tests`](../openspec/changes/pc-900-vm-kernel-tests/proposal.md) | Kernel interface tests in a disposable VM, postponed from earlier changes | pc-002, pc-015, pc-107, pc-205, pc-501 |
| 56 | [`pc-901-arch-packages`](../openspec/changes/pc-901-arch-packages/proposal.md) | Arch packages and hardened service | pc-900, pc-212, pc-304, pc-307, pc-309, pc-506 |
| 57 | [`pc-902-aarch64-musl-build`](../openspec/changes/pc-902-aarch64-musl-build/proposal.md) | aarch64 musl build and phone handoff | pc-506, pc-309 |
| 58 | [`pc-903-bench-measurements`](../openspec/changes/pc-903-bench-measurements/proposal.md) | Measured speeds, 1,000 transactions per bridge | pc-111, pc-304, pc-305, pc-306, pc-901 |
| 59 | [`pc-904-user-docs`](../openspec/changes/pc-904-user-docs/proposal.md) | Manuals, references and machinery safety guide | pc-901, pc-903 |
| 60 | [`pc-905-pc-release-candidate`](../openspec/changes/pc-905-pc-release-candidate/proposal.md) | Signed `0.1.0-rc.1` candidate for PC | pc-001 to pc-904, with pc-302 optional |

## Hardware needed

No USB bridge was connected to the PC on 2026-12-23.

| Needed for | Hardware |
|---|---|
| `pc-013`, `pc-016` | MCP2221A, CP2112, BME280, pull-ups, LED or relay with driver stage, multimeter |
| `pc-111` | Two candleLight CAN adapters, FX2 logic analyzer, USB-UART cable, two isolated RS-485 adapters, Raspberry Pi Pico or similar |
| `pc-302` (optional) | CH341A programmer, 3.3 V SPI flash, SOIC-8 clip |
| `pc-303` to `pc-305` | CH347T or CH347F, 3.3 V SPI flash with known content |
| `pc-306` | FX2 logic analyzer |
| `pc-501`, `pc-506` | Any BLE device and an ESP32 or similar network board |

## Where this departs from the documents

1. **Sessions move from M1 to M0** (`pc-008`), because the first writes must already be recorded.
2. **Modbus is split** into passive listening (`pc-108`) and active reading (`pc-109`). Reading registers transmits requests on RS-485, which contradicts "listen only".
3. **PRU-21 closes in two parts:** CLI and D-Bus in `pc-111`, network in `pc-504`.
4. **sigrok decoders are used only for logic captures** (`pc-307`). The specification and the research disagree on this.
5. **J1939 is decoded from raw CAN frames**, without the kernel's J1939 socket, to keep a single receive-only path.
6. **Kernel simulators come near the end** (`pc-900`). Until then, integration tests run in Docker with fake buses, because containers share the PC's kernel. Decided by Germán on 2026-12-23. The first load of the CH347 module (`pc-303`) also needs a VM, so it waits for his go-ahead.
7. **M5 software comes before the phone**, because this PC has the radios needed to develop it.

## Open decisions

The proposals use the default shown. Germán has not confirmed them, except where noted.

Decided by Germán on 2026-12-23: active Modbus reading is allowed, with functions 01 to 04 only, after listening for at least 10 seconds and with explicit confirmation (`pc-109`).

| Decision | Default in the proposals | Needed before |
|---|---|---|
| CI host | GitHub; the repository is already there, private until the trademark search | `pc-002` |
| D-Bus name | `eco.interpres`, provisional | `pc-901` |
| CLI name | `interpres-cli`, provisional | `pc-901` |
| CH341A as second SPI path | Included, optional | `pc-302` |
| BLE traffic format | btsnoop capture left out of `pc-501`; the specification lists BLE traffic capture | before closing `pc-501` |
| Remote assistance | View only | `pc-504` |
| Documentation license; DCO or assignment | Undecided | `pc-904` |
| Trademark search for Interpres and Glossa | Not done | publishing anything |
