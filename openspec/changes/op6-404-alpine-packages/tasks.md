# Tasks

## 1. Packages

- [ ] 1.1 Write the APKBUILD files, with the licenses and notices of `pc-901` and sigrok in a package of its own that is optional; verify with `abuild` checks and `pmbootstrap build --arch aarch64`, and that the name of sigrok's firmware package exists in Alpine.
- [ ] 1.2 Build Glossa in the aarch64 environment; verify that it opens on the phone.
- [ ] 1.3 Create the signed repository, private until publication is approved; verify installation, update and removal without losing sessions.

## 2. Service

- [ ] 2.1 Write the OpenRC script and its capability; verify start, failure and stop under each init system.
- [ ] 2.2 Check internal buses by permissions only, without opening any; verify the list with Germán and automate it as the phone's PRU-23.
- [ ] 2.3 Write `docs/installation-phone.md`; verify by following it on a clean image.
- [ ] 2.4 Package the BLE capture helper for each init system; verify its single capability, or leave the function out where that is not possible.
