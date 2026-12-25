# Design

## Context

The packages exist only as partial files used in development. Permanent names require the domain, CLI name and trademark search.

## Goals / Non-Goals

**Goals:**

- Local installation identical to the future publication.

**Non-Goals:**

- Publishing to AUR or creating Alpine packages.

## Decisions

### One PKGBUILD with split packages, plus one for DKMS

User space shares a version and source; the module has another license and lifecycle.

### Hardening tested by protocol

`PrivateDevices` and `PrivateUsers` cannot be used because they block devices or network capability. The rest is enabled and tested one at a time.

### The service is not enabled automatically

Follows Arch practice; the installation message explains how to start it.

### `cargo auditable` with a frozen lock

The binary carries its dependency list and builds without the network after fetching.

## Risks / Trade-offs

- [Hardening breaks a bridge without a clear error] → Run all hardware tests using the installed package, not the source tree.
- [Names are not settled in time] → Block this change's publication, not development with provisional names.

## Found while applying

- `systemd-analyze security` gives the service 2.4, "OK". The unit says which limits are left out and why.
- The nine cases of `tests/vm` ran with the hardened unit, and one of them captures Bluetooth traffic through `interpres-ble-capture.socket`.
- `tests/vm/guest/check-packages` upgrades by installing the same version again, since there is only one.
- `namcap` still says that the recipe has no `url` nor maintainer, which wait for the publication, and asks for build dependencies that `base-devel` or others already bring.
- The dependency is `libgcc`, not `gcc-libs`: Arch separated them, and the programs use only the first one.
