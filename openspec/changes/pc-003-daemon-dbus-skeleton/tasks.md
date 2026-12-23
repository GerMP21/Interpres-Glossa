# Tasks

## 1. Contract

- [x] 1.1 Define types, errors and version in `interpres-api`; verify with serialization and major-mismatch tests.

## 2. Daemon

- [x] 2.1 Implement the zbus service and root refusal; verify in Docker on a test D-Bus.
- [x] 2.2 Implement flags and capabilities; verify defaults, an invalid file and a flag that was not compiled.

## 3. Service

- [x] 3.1 Add the systemd unit with restart on failure, sysusers and D-Bus policy; verify with `systemd-analyze verify` and inspect the restart policy; the restart itself is checked in `pc-900`.
- [x] 3.2 Document the contract in `docs/api.md`; verify its examples with `busctl` in Docker.
