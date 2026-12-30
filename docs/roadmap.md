# Roadmap to version 0.1

The implementation order: 81 atomic OpenSpec changes in eight stages, from this CachyOS PC to a real job in the field with the phone, and six for after the MVP. Each has a full plan in `openspec/changes/<name>/`, or in `openspec/changes/archive/` once it is complete. Check live status with `openspec list`.

Reviewed on 2026-12-23 against the four PDFs in `docs/pdfs/`. What changed is at the [end](#changes-of-the-2026-12-23-review).

## How names work

The prefix says where the work is done, and the hundreds digit is the PRD milestone, so `pc-104` belongs to M1.

| Prefix | Where | PRD milestones |
|---|---|---|
| `pc-` | This computer | M0 to M3, the software of M5, and `pc-9xx` for the PC release |
| `op6-` | OnePlus 6 with Nura | M4, and the radios of M5 on the phone |
| `field-` | Real machines and clients | M6 and version 0.1 |

## Dependency overview

```
pc-0xx --> pc-1xx --> pc-2xx --> pc-213 --> pc-3xx --> pc-5xx --> pc-9xx
                |                                                   |
                |          phone arrives                            v
                |               +--> op6-401 --> op6-402 --> op6-403 to 408
                |                                                   |
                +--> field-601 --> field-602, field-603 --> field-604 --> 0.1
```

The table order respects every dependency. Hardware changes can wait while software changes continue, but a milestone is not accepted until its bench change passes.

## Stage 0: Foundation and bench bridges (PRD M0)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 1 | [`pc-001-workspace-licensing`](../openspec/changes/archive/2026-12-26-pc-001-workspace-licensing/proposal.md) | Git, Rust workspace, SPDX and license checks, `just check` | none |
| 2 | [`pc-002-docker-test-harness`](../openspec/changes/archive/2026-12-26-pc-002-docker-test-harness/proposal.md) | Integration tests in Docker, plus CI definition | pc-001 |
| 3 | [`pc-003-daemon-dbus-skeleton`](../openspec/changes/archive/2026-12-26-pc-003-daemon-dbus-skeleton/proposal.md) | Unprivileged daemon, D-Bus API, versions, capabilities, flags | pc-001, pc-002 |
| 4 | [`pc-004-cli-oneshot`](../openspec/changes/archive/2026-12-26-pc-004-cli-oneshot/proposal.md) | One-shot CLI, `--json`, exit codes | pc-003 |
| 5 | [`pc-005-udev-bridge-allowlist`](../openspec/changes/archive/2026-12-26-pc-005-udev-bridge-allowlist/proposal.md) | Access only to known USB bridges (PRU-23) | pc-003 |
| 6 | [`pc-006-bridge-hotplug`](../openspec/changes/archive/2026-12-26-pc-006-bridge-hotplug/proposal.md) | Hotplug, bridge identity and declared limits | pc-004, pc-005 |
| 7 | [`pc-007-bus-lease-errors`](../openspec/changes/archive/2026-12-26-pc-007-bus-lease-errors/proposal.md) | Exclusive access, timeouts, exact errors | pc-006 |
| 8 | [`pc-008-session-core`](../openspec/changes/archive/2026-12-26-pc-008-session-core/proposal.md) | Automatic sessions, transactions, losses, crash recovery | pc-007 |
| 9 | [`pc-009-i2c-read`](../openspec/changes/archive/2026-12-26-pc-009-i2c-read/proposal.md) | I2C scan and register reads | pc-008 |
| 10 | [`pc-010-write-guard`](../openspec/changes/pc-010-write-guard/proposal.md) | polkit, target voltage, write log | pc-008 |
| 11 | [`pc-011-i2c-write`](../openspec/changes/archive/2026-12-26-pc-011-i2c-write/proposal.md) | Authorized I2C writes and EEPROM warning | pc-009, pc-010 |
| 12 | [`pc-012-gpio-lines`](../openspec/changes/pc-012-gpio-lines/proposal.md) | GPIO read, write and edges | pc-010 |
| 13 | [`pc-013-adc-iio`](../openspec/changes/archive/2026-12-26-pc-013-adc-iio/proposal.md) | MCP2221 ADC in volts | pc-012 |
| 14 | [`pc-014-cli-buspirate-syntax`](../openspec/changes/archive/2026-12-26-pc-014-cli-buspirate-syntax/proposal.md) | Interactive `[0x50 0x00 r:8]` syntax | pc-011, pc-012, pc-013 |
| 15 | [`pc-015-chip-profiles`](../openspec/changes/archive/2026-12-26-pc-015-chip-profiles/proposal.md) | BME280 values with units | pc-011 |
| 16 | [`pc-016-m0-bench-acceptance`](../openspec/changes/pc-016-m0-bench-acceptance/proposal.md) | M0 accepted on real hardware | pc-001 to pc-015 |

## Stage 1: Serial, CAN and Modbus (PRD M1)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 17 | [`pc-101-stream-channel`](../openspec/changes/archive/2026-12-26-pc-101-stream-channel/proposal.md) | High-rate live data with loss counters | pc-008 |
| 18 | [`pc-102-uart-terminal`](../openspec/changes/archive/2026-12-26-pc-102-uart-terminal/proposal.md) | UART and RS-232 | pc-010, pc-101 |
| 19 | [`pc-103-uart-autobaud`](../openspec/changes/archive/2026-12-26-pc-103-uart-autobaud/proposal.md) | Passive speed detection | pc-102 |
| 20 | [`pc-104-can-listen-only`](../openspec/changes/archive/2026-12-26-pc-104-can-listen-only/proposal.md) | CAN with two no-transmit barriers | pc-101 |
| 21 | [`pc-105-can-log-stats`](../openspec/changes/archive/2026-12-26-pc-105-can-log-stats/proposal.md) | candump recording, filters, statistics | pc-104 |
| 22 | [`pc-106-j1939-decode`](../openspec/changes/archive/2026-12-26-pc-106-j1939-decode/proposal.md) | PGN, SPN, DM1 and user tables | pc-105 |
| 23 | [`pc-107-isobus-nodes`](../openspec/changes/archive/2026-12-26-pc-107-isobus-nodes/proposal.md) | Who is on the ISOBUS and who does not answer | pc-106 |
| 24 | [`pc-108-modbus-sniff`](../openspec/changes/archive/2026-12-26-pc-108-modbus-sniff/proposal.md) | Passive Modbus RTU listening | pc-102 |
| 25 | [`pc-109-modbus-active-read`](../openspec/changes/archive/2026-12-26-pc-109-modbus-active-read/proposal.md) | Guarded Modbus reads that transmit requests | pc-010, pc-108 |
| 26 | [`pc-110-session-export`](../openspec/changes/archive/2026-12-26-pc-110-session-export/proposal.md) | Single verifiable session file | pc-105 |
| 27 | [`pc-111-m1-safety-acceptance`](../openspec/changes/pc-111-m1-safety-acceptance/proposal.md) | M1 accepted; electrical proof of listen-only | pc-016, pc-103, pc-107, pc-109, pc-110 |

## Stage 2: Glossa and licenses (PRD M2)

All are implemented. `pc-212` waits for Orca and the bench, and `pc-216` for a hub that limits the current. `pc-213` to `pc-216` come from the review of the PDFs of 2026-12-23, and `pc-217` from a decision of 2026-12-24. It waits for Germán: its review of origin and one confirmation.

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 28 | [`pc-201-glossa-shell`](../openspec/changes/archive/2026-12-26-pc-201-glossa-shell/proposal.md) | Adaptive window, connection, errors, translations | pc-008 |
| 29 | [`pc-202-glossa-devices`](../openspec/changes/archive/2026-12-26-pc-202-glossa-devices/proposal.md) | Home and protocol selector (CU-01) | pc-201, pc-010 |
| 30 | [`pc-203-glossa-live-log`](../openspec/changes/archive/2026-12-26-pc-203-glossa-live-log/proposal.md) | Smooth, bounded live log | pc-201, pc-101 |
| 31 | [`pc-204-glossa-i2c`](../openspec/changes/archive/2026-12-26-pc-204-glossa-i2c/proposal.md) | I2C map, console and profiles (CU-02) | pc-015, pc-202, pc-203 |
| 32 | [`pc-205-glossa-gpio-adc`](../openspec/changes/archive/2026-12-26-pc-205-glossa-gpio-adc/proposal.md) | GPIO and ADC (CU-05) | pc-012, pc-013, pc-204 |
| 33 | [`pc-206-glossa-uart`](../openspec/changes/archive/2026-12-26-pc-206-glossa-uart/proposal.md) | Serial terminal (CU-04) | pc-103, pc-203, pc-204 |
| 34 | [`pc-207-glossa-can-j1939`](../openspec/changes/archive/2026-12-26-pc-207-glossa-can-j1939/proposal.md) | CAN, faults and ISOBUS nodes (CU-06) | pc-107, pc-203, pc-204 |
| 35 | [`pc-208-glossa-modbus`](../openspec/changes/archive/2026-12-26-pc-208-glossa-modbus/proposal.md) | Listening and reading, clearly separated (CU-07) | pc-109, pc-204 |
| 36 | [`pc-209-glossa-sessions`](../openspec/changes/archive/2026-12-26-pc-209-glossa-sessions/proposal.md) | Search, detail and export (CU-10) | pc-110, pc-201 |
| 37 | [`pc-210-session-report`](../openspec/changes/archive/2026-12-26-pc-210-session-report/proposal.md) | Readable client report | pc-209 |
| 38 | [`pc-211-command-scripts`](../openspec/changes/archive/2026-12-26-pc-211-command-scripts/proposal.md) | Repeatable sequences and equivalent CLI command | pc-014, pc-204 |
| 39 | [`pc-212-glossa-m2-acceptance`](../openspec/changes/pc-212-glossa-m2-acceptance/proposal.md) | Accessibility, visual tests, M2 accepted | pc-202 to pc-211 |
| 40 | [`pc-213-mixed-licensing`](../openspec/changes/archive/2026-12-26-pc-213-mixed-licensing/proposal.md) | Permissive decoders and client library; sample data; DCO | pc-001, pc-211 |
| 41 | [`pc-214-session-format`](../openspec/changes/archive/2026-12-26-pc-214-session-format/proposal.md) | Complete session metadata and published format | pc-110, pc-210, pc-213 |
| 42 | [`pc-215-glossa-settings`](../openspec/changes/pc-215-glossa-settings/proposal.md) | Flags, usual voltage and renderer (screen 13) | pc-201, pc-202, pc-010 |
| 43 | [`pc-216-usb-power-warning`](../openspec/changes/pc-216-usb-power-warning/proposal.md) | Warning when the kernel reports overcurrent (SEG-20) | pc-006, pc-008, pc-202 |
| 44 | [`pc-217-permissive-licensing`](../openspec/changes/pc-217-permissive-licensing/proposal.md) | MIT OR Apache-2.0 for everything that we wrote | pc-213, pc-215, pc-507 |

## Stage 3: SPI and logic analyzer (PRD M3)

All are implemented. `pc-302` to `pc-306` and `pc-308` wait for the bench, and `pc-303` also for DKMS and a VM. `pc-306` also waits for PulseView.

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 45 | [`pc-301-spi-core`](../openspec/changes/archive/2026-12-26-pc-301-spi-core/proposal.md) | SPI engine and simulator | pc-014, pc-213 |
| 46 | [`pc-302-ch341a-spi`](../openspec/changes/pc-302-ch341a-spi/proposal.md) | Optional second SPI path with an in-kernel driver | pc-301 |
| 47 | [`pc-303-ch347-dkms`](../openspec/changes/pc-303-ch347-dkms/proposal.md) | Reviewed CH347 module for the installed kernels | pc-001, pc-301 |
| 48 | [`pc-304-ch347-bridge`](../openspec/changes/pc-304-ch347-bridge/proposal.md) | Experimental CH347 support behind a flag | pc-303, pc-009, pc-012, pc-102 |
| 49 | [`pc-305-spi-flash-dump`](../openspec/changes/pc-305-spi-flash-dump/proposal.md) | Read-only, verified flash dumps (CU-03) | pc-301, pc-213; for hardware acceptance, pc-302 or pc-304 |
| 50 | [`pc-306-logic-capture`](../openspec/changes/pc-306-logic-capture/proposal.md) | FX2 captures in `.sr` | pc-008, pc-005, pc-101, pc-214 |
| 51 | [`pc-307-logic-decode`](../openspec/changes/archive/2026-12-26-pc-307-logic-decode/proposal.md) | I2C, SPI and UART decoding over captures | pc-306, pc-213 |
| 52 | [`pc-308-glossa-spi-flash`](../openspec/changes/pc-308-glossa-spi-flash/proposal.md) | Guided flash copy | pc-204, pc-305 |
| 53 | [`pc-309-glossa-waveform`](../openspec/changes/archive/2026-12-26-pc-309-glossa-waveform/proposal.md) | Waveform, annotations and cursors | pc-307, pc-201 |

## Stage 5: Radios and network on the PC (PRD M5)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 54 | [`pc-501-ble-gatt`](../openspec/changes/pc-501-ble-gatt/proposal.md) | BLE scan, read and subscribe | pc-008, pc-101, pc-214 |
| 55 | [`pc-502-wifi-status`](../openspec/changes/archive/2026-12-26-pc-502-wifi-status/proposal.md) | WiFi networks and signal | pc-008, pc-101 |
| 56 | [`pc-503-udp-tcp`](../openspec/changes/archive/2026-12-26-pc-503-udp-tcp/proposal.md) | UDP and TCP messages | pc-010, pc-101 |
| 57 | [`pc-504-net-api-readonly`](../openspec/changes/archive/2026-12-26-pc-504-net-api-readonly/proposal.md) | Read-only network API (PRU-24, rest of PRU-21) | pc-101, pc-109, pc-110, pc-213, pc-214 |
| 58 | [`pc-505-remote-assist`](../openspec/changes/pc-505-remote-assist/proposal.md) | Remote viewing (CU-11) | pc-504, pc-207, pc-209 |
| 59 | [`pc-506-glossa-ble-net`](../openspec/changes/pc-506-glossa-ble-net/proposal.md) | BLE, WiFi and network screens (CU-08, CU-09) | pc-203, pc-204, pc-215, pc-501, pc-502, pc-503 |
| 60 | [`pc-507-ble-traffic-capture`](../openspec/changes/pc-507-ble-traffic-capture/proposal.md) | Traffic of one BLE device as btsnoop, through a separate helper | pc-501, pc-506, pc-214 |

## Stage 9: PC release

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 61 | [`pc-900-vm-kernel-tests`](../openspec/changes/pc-900-vm-kernel-tests/proposal.md) | Kernel interface tests in a disposable VM, postponed from earlier changes | pc-002, pc-015, pc-107, pc-205, pc-216, pc-501 |
| 62 | [`pc-901-arch-packages`](../openspec/changes/pc-901-arch-packages/proposal.md) | Arch packages and hardened service | pc-900, pc-212 to pc-216, pc-304, pc-307, pc-309, pc-506, pc-507 |
| 63 | [`pc-902-aarch64-musl-build`](../openspec/changes/archive/2026-12-26-pc-902-aarch64-musl-build/proposal.md) | aarch64 musl build and phone handoff | pc-506, pc-309 |
| 64 | [`pc-903-bench-measurements`](../openspec/changes/pc-903-bench-measurements/proposal.md) | Measured speeds, 1,000 transactions per bridge | pc-111, pc-304, pc-305, pc-306, pc-901 |
| 65 | [`pc-904-user-docs`](../openspec/changes/pc-904-user-docs/proposal.md) | Manuals, references and machinery safety guide | pc-213, pc-901, pc-903 |
| 66 | [`pc-905-pc-release-candidate`](../openspec/changes/pc-905-pc-release-candidate/proposal.md) | Signed `0.1.0-rc.1` candidate for PC | pc-001 to pc-904, with pc-302 optional |
| 67 | [`pc-906-library-publication`](../openspec/changes/pc-906-library-publication/proposal.md) | Decoders and client library ready for crates.io | pc-213, pc-217, pc-307, pc-904, pc-905 |
| 68 | [`pc-907-wiki`](../openspec/changes/pc-907-wiki/proposal.md) | Overview pages, and the GitHub wiki made from the manual | pc-904 |

Seen on 2026-12-25: the packages, the aarch64 build, the manual and both libraries are ready without hardware. The candidate waits for the bench, the signing key and the trademark search; [its status](../openspec/changes/pc-905-pc-release-candidate/status.md) lists everything.

## Stage 4: The phone (PRD M4)

`op6-401` and `op6-402` do not need the PC release: **they start as soon as the phone arrives**, because they decide whether it can be the tool.

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 69 | [`op6-401-first-day`](../openspec/changes/op6-401-first-day/proposal.md) | Whether the phone can be the tool: Nura, USB host, BLE, NFC | the phone; no software |
| 70 | [`op6-402-kernel-options`](../openspec/changes/op6-402-kernel-options/proposal.md) | Own kernel with the missing options, and a request to Nura only if Germán writes it | op6-401 |
| 71 | [`op6-403-ch347-phone-module`](../openspec/changes/op6-403-ch347-phone-module/proposal.md) | CH347 module for the phone | pc-303, op6-402 |
| 72 | [`op6-404-alpine-packages`](../openspec/changes/op6-404-alpine-packages/proposal.md) | Alpine packages, systemd and OpenRC, internal buses out of reach | pc-901, pc-902, op6-402, op6-403 |
| 73 | [`op6-405-glossa-on-phone`](../openspec/changes/op6-405-glossa-on-phone/proposal.md) | Fluidity, touch and battery, measured | op6-404, pc-215, pc-309, pc-506 |
| 74 | [`op6-406-nfc-read`](../openspec/changes/op6-406-nfc-read/proposal.md) | Optional (P2): read NFC tags | op6-401, op6-402, pc-506 |
| 75 | [`op6-407-infrared`](../openspec/changes/op6-407-infrared/proposal.md) | Optional (P2): record and send infrared codes | pc-010, pc-506, op6-402 |
| 76 | [`op6-408-m4-acceptance`](../openspec/changes/op6-408-m4-acceptance/proposal.md) | Complete bench and CU-01 to CU-12 on the phone | op6-403, op6-404, op6-405, pc-903, pc-905 |

## Stage 6: Machinery in the field and version 0.1 (PRD M6)

| # | Change | Delivers | Depends on |
|---|---|---|---|
| 77 | [`field-601-isolated-adapter`](../openspec/changes/field-601-isolated-adapter/proposal.md) | Accepted isolated adapters for CAN and RS-485 | pc-111 |
| 78 | [`field-602-machine-recording`](../openspec/changes/field-602-machine-recording/proposal.md) | Real machine traffic, completely accounted for | field-601, pc-107, pc-207 |
| 79 | [`field-603-modbus-equipment`](../openspec/changes/field-603-modbus-equipment/proposal.md) | Real Modbus equipment, listened to and read | field-601, pc-109, pc-208 |
| 80 | [`field-604-first-client-work`](../openspec/changes/field-604-first-client-work/proposal.md) | A paid job with the phone, and a technician guided remotely | op6-408, field-601, pc-210, pc-505, and field-602 or field-603 |
| 81 | [`field-605-release-0-1`](../openspec/changes/field-605-release-0-1/proposal.md) | M6 accepted and version 0.1 | field-602, field-603, field-604, pc-904, pc-905 |

## After the MVP

Nothing before waits for these changes.

| # | Change | Result | Depends on |
|---|---|---|---|
| 82 | [`pc-508-radio-spectrum`](../openspec/changes/pc-508-radio-spectrum/proposal.md) | Spectrum with an RTL-SDR, which only receives | pc-005, pc-101, pc-203, pc-210, pc-214, pc-306 |
| 83 | [`pc-509-radio-sensors`](../openspec/changes/pc-509-radio-sensors/proposal.md) | Known sensors of 433 and 915 MHz, saving only the chosen ones | pc-508 |
| 84 | [`pc-510-modbus-tcp-read`](../openspec/changes/pc-510-modbus-tcp-read/proposal.md) | One Modbus device over the network, with functions 01 to 04 | pc-109, pc-208, pc-503 |
| 85 | [`pc-511-more-chip-profiles`](../openspec/changes/pc-511-more-chip-profiles/proposal.md) | INA219, ADS1115, SHT31 and DS3231 with units | pc-015, pc-204 |
| 86 | [`pc-512-current-loop`](../openspec/changes/pc-512-current-loop/proposal.md) | Sensors of 4 to 20 mA, with the state of the loop | pc-013, pc-205, pc-210, pc-511 |
| 87 | [`pc-513-lora-sensors`](../openspec/changes/pc-513-lora-sensors/proposal.md) | Telemetry of Meshtastic nodes, through a Heltec V3 | pc-102, pc-203, pc-210, pc-214, pc-509 |
| 88 | [`pc-514-bridge-facts`](../openspec/changes/pc-514-bridge-facts/proposal.md) | ADC, voltages, serial errors and lines by the facts of each bridge, not of the MCP2221 | pc-007, pc-012, pc-013, pc-103, pc-205 |
| 89 | [`pc-515-pico-bridge`](../openspec/changes/pc-515-pico-bridge/proposal.md) | A Raspberry Pi Pico with its own firmware as an experimental bridge: I2C, SPI, serial ports, ADC and GPIO | pc-006, pc-009, pc-012, pc-013, pc-102, pc-301, pc-304, pc-514, pc-900 |
| 90 | [`pc-516-gpio-edges`](../openspec/changes/pc-516-gpio-edges/proposal.md) | GPIO edges with every loss counted, which closes RF-13 | pc-012, pc-101, pc-203, pc-214, pc-515 |
| 91 | [`pc-517-pico-logic-analyzer`](../openspec/changes/pc-517-pico-logic-analyzer/proposal.md) | The logic analyzer of the Pico, with triggers | pc-306, pc-307, pc-309, pc-515 |
| 92 | [`pc-518-one-wire`](../openspec/changes/pc-518-one-wire/proposal.md) | DS18B20 thermometers through 1-Wire | pc-010, pc-015, pc-210, pc-214, pc-515 |
| 93 | [`pc-519-pwm-output`](../openspec/changes/pc-519-pwm-output/proposal.md) | PWM signals that stop with their client | pc-010, pc-012, pc-205, pc-214, pc-515 |

Asked for by Germán on 2026-12-26, who also decided two things that day: Modbus TCP is read without listening first, since a network has no shared line, but with a confirmation for each device; and the LoRa board uses the firmware of Meshtastic. The second one needs a small program of ours under GPL-3.0, apart from the rest, which Germán accepted on 2026-12-27.

## Requirements by milestone

Every requirement of the PRD has a change that cites it, except PRU-01, whose unit tests are part of every change.

| PRD version 0.1 needs | Closed by |
|---|---|
| M0 to M3 accepted | `pc-016`, `pc-111`, `pc-212`, `pc-305` with `pc-309` |
| M4 accepted | `op6-408` |
| M5 accepted | `pc-504`, `pc-505`, `pc-506` on the PC and `op6-408` on the phone |
| M6 accepted | `field-601` to `field-605` |
| Complete documentation (RNF-31) | `pc-904`, `op6-404`, `field-605` |
| Published session format (CC-BY-4.0) | `pc-214`, published by `field-605` |
| PRU-20 to PRU-25 without exceptions | `pc-905`, `op6-408`, `field-605` |

NFC, infrared and the CH341A are optional: version 0.1 does not wait for them.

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
| `op6-401` onwards | OnePlus 6 whose bootloader can be unlocked, and two USB-C hubs or docks with USB-PD and their own supply |
| `op6-406`, `op6-407` (optional) | Own NFC tags; USB infrared transceiver |
| `field-601` onwards | Isolated CAN and RS-485 adapters, 12 and 24 V bench supply, connectors for J1939 and ISOBUS |
| `field-602`, `field-603` | A machine and a Modbus device, with written permission of their owners |

## Where this departs from the documents

1. **Sessions move from M1 to M0** (`pc-008`), because the first writes must already be recorded.
2. **Modbus is split** into passive listening (`pc-108`) and active reading (`pc-109`). The PRD says that code that transmits on Modbus is not compiled, but reading a register sends a request. Germán allowed functions 01 to 04.
3. **PRU-21 closes in two parts:** CLI and D-Bus in `pc-111`, network in `pc-504`.
4. **J1939 is decoded from raw CAN frames**, without the kernel's J1939 socket, to keep a single receive-only path.
5. **Kernel simulators come near the end** (`pc-900`). Until then, integration tests run in Docker with fake buses, because containers share the PC's kernel. Decided by Germán on 2026-12-23, and allowed to run on this PC on 2026-12-25. The first load of the CH347 module (`pc-303`) also happens in a VM.
6. **M5 software comes before the phone**, because this PC has the radios needed to develop it.
7. **A sixth crate, `interpres-common`** (`pc-213`), holds the parts of the tool that are neither decoders nor client library.
8. **OBD-II decoding is not in the MVP.** The specification lists it among the MVP's decoders, but its protocol table and the PRD leave OBD-II for stage 2.
9. **sigrok runs as a separate program** (`pc-306`), although the specification mentions `libsigrok`.
10. **Directories have English names:** `docs/session-format/` and `tests/data/` instead of `docs/formato-sesion/` and `tests/datos/`.

## Open decisions

The proposals use the default shown. Germán has not confirmed them, except where noted.

Decided by Germán on 2026-12-23: active Modbus reading, with functions 01 to 04 only, after listening for at least 10 seconds and with explicit confirmation (`pc-109`); and the DCO without CLA, CC-BY-4.0 for the session format and CC0-1.0 for sample data. Also: reports, scripts and session files go in the crate `interpres-common` (`pc-213`); the two libraries are published on crates.io, but only after the trademark search (`pc-906`); and BLE traffic is captured (`pc-507`). The separate helper for that capture is a proposal that keeps the daemon's only capability.

Decided by Germán on 2026-12-24: everything that we wrote is MIT OR Apache-2.0, also the documentation ([ADR 0012](adr/0012-our-code-is-permissive.md), `pc-217`).

Decided by Germán on 2026-12-25: VMs may run on this PC, one at a time (`pc-900`); the D-Bus name stays `eco.interpres`, the command `interpres-cli` and the packages `interpres`, `interpres-cli`, `glossa` and `interpres-ch347-dkms` (`pc-901`), all still subject to the trademark search.

Decided by Germán on 2026-12-25, later: the repository is public, with its whole history, after they found no conflict for the names in Uruguay. Packages, libraries and releases are still not published.

Decided by Germán on 2026-12-27: the reader of LoRa is a separate program under GPL-3.0-only, in `helpers/`, with its own package ([ADR 0016](adr/0016-the-lora-reader-is-a-separate-gpl-program.md)). On 2026-12-30, that it is built with a simulated board before trying the real ones.

Decided by Germán on 2026-12-28: a Raspberry Pi Pico with the firmware [Pico USB I/O Board](https://github.com/GerMP21/pico-io-bridge) is accepted as a bridge, as the only exception to not using a microcontroller board ([ADR 0017](adr/0017-one-microcontroller-board-is-a-bridge.md), `pc-515`). It is experimental and off by default until the bench. Recording its ADC without stopping is left out, because it needs to write in `/sys`.

Decided by Germán on 2026-12-28, later: the manual and both READMEs propose the Raspberry Pi Pico H as the main way to get started. They keep saying that it is experimental, and that nobody has used a real one, until the bench accepts it.

| Decision | Default in the proposals | Needed before |
|---|---|---|
| CI host | GitHub, in a public repository | in use |
| CH341A as second SPI path | Included, optional | `pc-302` |
| Remote assistance | View only; the technician chooses the tunnel | `pc-504` |
| Phone unit and USB-C hub | To choose, with two hubs to try | `op6-401` |
| Whether Germán writes a request to Nura for the missing options. Nura forbids contributions made with AI, so nothing prepared here can be sent | Own kernel | `op6-402` |
| Where the Alpine packages live | Own repository | after `op6-404` |
| Field adapter | Purchased and isolated; no own design | `field-601` |
| Recommended RS-485 adapters | Automatic direction | `field-601` |
| Which machine and whose permission | To choose | `field-602` |
| Trademark search for Interpres and Glossa | Uruguay: no conflict, says Germán on 2026-12-25. Other countries: not done | publishing packages, libraries or releases |

## Questions for a lawyer

From the licensing document and the PRD. This project gives no legal advice; the answers belong to a lawyer.

| Question | Needed before |
|---|---|
| Use and registration of the names; citing "Bus Pirate" only in neutral comparisons | publishing anything |
| Whether the J1939 and ISOBUS documents limit publishing a decoder, and whether our method keeps it clean | `pc-906` |
| Whether running `sigrok-cli` as a separate program keeps our license apart from its GPL, also in a prepared phone | publishing anything |
| Whether a client or employer could have rights over the code, and what applies to code written with AI | publishing anything |
| Whether the limits and numbers that were read in kernel drivers are only facts ([`SOURCES.md`](../crates/SOURCES.md)) | publishing anything |
| Validity of the MIT and Apache-2.0 licenses and the DCO in Uruguay | accepting the first contribution |
| What must be delivered with a prepared phone, and consumer law | selling phones, after 0.1 |

## Changes of the 2026-12-23 review

- **New for this PC:** `pc-213` (licenses), `pc-214` (complete and published session format), `pc-215` (settings screen), `pc-216` (overcurrent warning) `pc-507` (BLE traffic capture) and `pc-906` (libraries).
- **New stages:** the phone (`op6-401` to `op6-408`) and the field (`field-601` to `field-605`, before reserved as `campo-6xx`).
- **Rewritten:** `pc-307` uses our own decoders instead of sigrok's.
- **Corrected:** `pc-301`, `pc-303`, `pc-305`, `pc-306`, `pc-309`, `pc-501`, `pc-504` to `pc-506` and `pc-900` to `pc-905`.
- **Reapplied on 2026-12-24:** `pc-003`, `pc-006`, `pc-007`, `pc-201`, `pc-204` to `pc-209` and `pc-212` were compared with the PDFs and got new tasks, already done except those of the bench.
- **Not changed:** the finished parts of older changes still name `interpres-api` and `interpres-proto`, which `pc-213` renamed.
