<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Docker tests

Integration tests run in a container with no privileges, network, hardware or write access to the project.

```bash
just docker-test                            # isolation, service files and all tests except Glossa's
tests/docker/run cargo test --locked --offline -p interpres-decoders
tests/docker/check-network                  # the tests between computers, in internal networks
tests/docker/check-capabilities             # which privileges each program has
DOCKER_TIMEOUT=60 tests/docker/run COMMAND  # stop after 60 seconds; the default is 600
```

The container is limited to one processor and 1.5 GB so it does not disturb other programs; `DOCKER_CPUS` and `DOCKER_MEMORY` change that.

The runner returns the command's exit code, 124 on timeout or 125 if Docker failed. The first run downloads and builds the image, which can take ten minutes or more. Later runs reuse it.

`check-capabilities` is the exception about privileges: it starts its container with those of the systemd units, to read which ones each program keeps. That container has no network either.

## Limits

Containers share the PC's kernel, so these tests cannot use simulated kernel buses such as `vcan`, `i2c-stub` or `gpio-sim`. **Never load those modules on the PC to make a test pass.**

Buses are replaced by fakes inside the daemon. They test our logic, not our kernel calls. The [tests in a VM](../vm/README.md) check the kernel's real interfaces.

## Images

`Dockerfile` has four targets, all pinned to the same day:

- `test`: Rust, D-Bus, polkit and socat, for `just docker-test`.
- `vm-tools`: compiles two programs of other projects for the tests in a VM.
- `vm`: adds QEMU, a kernel and BlueZ, so CI can run those tests.
- `check`: adds GTK and the license and audit tools, so CI can run `just check`.

Build output and downloaded crates live in the Docker volumes `interpres-test-target` and `interpres-test-cargo`, separate from the project's own `target/`.
