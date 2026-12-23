# Proposal

## Why

Integration tests need D-Bus, polkit, virtual serial ports and a clean system, without touching the work PC. Docker provides that now; tests that need their own kernel move to `pc-900`.

## What Changes

- Test image with the Rust toolchain and the services the tests need.
- `just docker-test`, which runs integration tests in an unprivileged container and returns their exit code.
- CI definition that uses the same commands as the PC.

## Capabilities

### New Capabilities

None. This is tooling, verification or documentation work: no specified behavior changes (`skip_specs: true`).

### Modified Capabilities

None.

## Impact

- Adds `tests/docker/`, a `justfile` recipe and CI configuration. Uses the Docker already installed.
- Depends on: pc-001
- PRD references: PRU-02; the kernel part of PRU-03 is in `pc-900`
