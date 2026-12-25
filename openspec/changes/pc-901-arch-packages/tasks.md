# Tasks

## 1. Packages

- [x] 1.1 Settle D-Bus, executable and package names with Germán; verify a single constant generates them all.
- [x] 1.2 Write the PKGBUILDs; verify with `namcap`, a build in a clean chroot, that each package installs the texts of its own licenses and the notices of its dependencies in `/usr/share/licenses/`, that ours say `MIT OR Apache-2.0`, that the CH347 module is a separate package under `GPL-2.0-only`, and that `sigrok-cli` is only an optional dependency.
- [x] 1.3 Package the BLE capture helper with its own user and service; verify that it has only `CAP_NET_RAW`, and the daemon only `CAP_NET_ADMIN`, and that the daemon can start a capture through `interpres-ble-capture.socket`, which was never run under systemd.

## 2. Service

- [x] 2.1 Apply hardening; verify `systemd-analyze security`, denied home access and each simulated protocol.
- [x] 2.2 Install udev, polkit, D-Bus, sysusers, tmpfiles and flags; verify owners and permissions, and that `50-interpres.rules` lets the daemon ask NetworkManager for a scan.

## 3. Lifecycle

- [x] 3.1 Test installation, upgrade and removal in a VM; verify sessions and configuration remain.
- [ ] 3.2 Repeat the hardware bench with installed packages; verify all bridges.
- [x] 3.3 Write `docs/installation-pc.md`; verify by following it in a clean VM.
