# Tasks

## 1. Packages

- [ ] 1.1 Write the APKBUILD files, with the licenses and notices of `pc-901` and sigrok in a package of its own that is optional; verify with `abuild` checks and `pmbootstrap build --arch aarch64`, and that the name of sigrok's firmware package exists in Alpine. *Written, and built with `abuild` and `apkbuild-lint` for x86_64. `sigrok-firmware-fx2lafw-bin` exists, only in testing. `pmbootstrap` for aarch64 is missing.*
- [ ] 1.2 Build Glossa in the aarch64 environment; verify that it opens on the phone.
- [x] 1.3 Create the signed repository, private until publication is approved; verify installation, update and removal without losing sessions. *`just alpine-package-test` passed on 2026-12-25, in Alpine for x86_64. The key is only for tests.*

## 2. Service

- [x] 2.1 Write the OpenRC script and its capability; verify start, failure and stop under each init system. *OpenRC in `just alpine-package-test`; systemd in `just package-test`, on Arch.*
- [ ] 2.2 Check internal buses by permissions only, without opening any; verify the list with Germán and automate it as the phone's PRU-23. *`tests/bench/check-internal-buses` works with the tools of Alpine and is part of the test. The list of the phone, with Germán, is missing.*
- [ ] 2.3 Write `docs/installation-phone.md`; verify by following it on a clean image. *Written. The commands of OpenRC were tried by the test, but nobody followed the page.*
- [x] 2.4 Package the BLE capture helper for each init system; verify its single capability, or leave the function out where that is not possible. *Only `CAP_NET_RAW` with both, checked by the same tests.*
