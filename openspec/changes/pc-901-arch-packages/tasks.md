# Tasks

## 1. Packages

- [ ] 1.1 Settle D-Bus, executable and package names with Germán; verify a single constant generates them all.
- [ ] 1.2 Write the PKGBUILDs; verify with `namcap`, a build in a clean chroot and that each package installs the texts of its own licenses.

## 2. Service

- [ ] 2.1 Apply hardening; verify `systemd-analyze security`, denied home access and each simulated protocol.
- [ ] 2.2 Install udev, polkit, D-Bus, sysusers, tmpfiles and flags; verify owners and permissions.

## 3. Lifecycle

- [ ] 3.1 Test installation, upgrade and removal in a VM; verify sessions and configuration remain.
- [ ] 3.2 Repeat the hardware bench with installed packages; verify all bridges.
- [ ] 3.3 Write `docs/installation-pc.md`; verify by following it in a clean VM.
