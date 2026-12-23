# Tasks

## 1. Virtual machine

- [ ] 1.1 Implement VM boot with a timeout; verify it exits by itself and a failing test yields a nonzero code.
- [ ] 1.2 Load modules and create simulated devices; verify `vcan0`, an `i2c-stub` adapter answering 0x76 and a `gpiochip` from inside.
- [ ] 1.3 Verify that `lsmod` on the PC is identical before and after `just vm-test`.

## 2. CI

- [ ] 2.1 Write the CI workflow calling `just check` and `just vm-test`; validate its syntax locally and note that running it needs a remote.

## 3. Spike

- [ ] 3.1 Try `hid-mcp2221` against a `uhid` device inside the VM; verify whether a `/dev/i2c-N` appears and record the result in `tests/vm/README.md`.
