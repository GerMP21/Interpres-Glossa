# Tasks

## 1. Virtual machine

- [x] 1.1 Obtain Germán's go-ahead to run VMs on this PC or limit them to CI; verify the answer is recorded in the roadmap.
- [x] 1.2 Correct the two known faults and add `just vm-test`; verify success, failure, kernel panic and hang return the right code.
- [x] 1.3 Load modules and create simulated devices; verify `vcan0`, an `i2c-stub` adapter answering 0x76 and a `gpiochip` from inside.
- [x] 1.4 Verify isolation with a new file, and that `lsmod` on the PC is the same before and after.

## 2. Postponed kernel checks

- [x] 2.1 Service (`pc-003`, `pc-005`): verify restart after killing the daemon under systemd, `i2c-dev` loading and PRU-23 with real udev rules.
- [x] 2.2 Hotplug (`pc-006`, `pc-202`): verify a `dummy_hcd` ACM port connected and disconnected twenty times, in the CLI and in Glossa.
- [x] 2.3 I2C (`pc-009`, `pc-011`, `pc-014`, `pc-015`, `pc-204`): verify scan, SMBus reads and writes, interactive syntax and the BME280 profile against `i2c-stub`.
- [x] 2.4 GPIO (`pc-012`, `pc-014`, `pc-205`): verify reads, outputs, release and edges against `gpio-sim`.
- [x] 2.5 CAN (`pc-101`, `pc-104` to `pc-107`, `pc-207`): verify reception, loss counters, rejection of `vcan` by a release build, and replay of a recording with can-utils.
- [x] 2.6 BLE (`pc-501`): verify scan, read and subscription against BlueZ's `btvirt`.

## 3. CI and spike

- [ ] 3.1 Add the VM job to CI; verify its syntax with `actionlint` and record the result of its first run.
- [x] 3.2 Try `hid-mcp2221` against a `uhid` device inside the VM; verify whether a `/dev/i2c-N` appears and record the result in `tests/vm/README.md`.
