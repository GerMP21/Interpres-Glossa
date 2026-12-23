# Design

## Context

Containers share the PC's kernel, so `vcan`, `i2c-stub`, `gpio-sim` and `dummy_hcd` would have to be loaded on the PC itself, which is not acceptable. Germán decided on 2026-12-23 to use Docker now and leave VMs for near the end.

## Goals / Non-Goals

**Goals:**

- No test loads kernel modules, reaches hardware or changes the project's files.
- Local tests and CI run the same thing.

**Non-Goals:**

- Checking real kernel interfaces, which belongs to `pc-900` and the hardware bench.

## Decisions

### Unprivileged container by default

No added capabilities, no devices, no network and a read-only project. A test that needs more must request it explicitly and explain why.

### Fake buses inside the daemon

Protocol and safety logic is tested with fakes behind the `sim` feature. They imitate our internal interface, not the kernel, so they never count as proof that a kernel call is correct.

### Separate build directory in a named volume

It avoids mixing artifacts with the host's `target/`, which has already caused a false failure.

### GitHub Actions

The private repository is already on GitHub. The logic stays in `just`, so CI only calls it.

## Risks / Trade-offs

- [Fakes hide mistakes in kernel calls] → List every kernel check still pending in `pc-900` and never report it as verified before then.
- [The image changes over time] → Pin the base image by digest and update it deliberately.
