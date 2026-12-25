# Tasks

## 1. Review

- [x] 1.1 Check license, origin and pinned commit; verify that every file can be distributed as GPL-2.0-only.
- [x] 1.2 Review the driver's memory, size, lock and disconnect handling; record findings and patches with their verification.

## 2. Build

- [ ] 2.1 Create the DKMS configuration; verify the build for 7.3.9 and LTS 6.18.68. *Written. `kernel/ch347/check-build` compiles both with the patches and options of `dkms.conf`, but DKMS itself is not installed here and has not run it.*
- [x] 2.2 Run `sparse` or `smatch` if available and build without warnings; verify and record the result. *Neither is installed. Both kernels compile with `W=1` and no warnings.*

## 3. Test

- [ ] 3.1 Obtain Germán's go-ahead for a VM, since this is the only safe place for a first load, and pass the USB device to it; verify nodes, one hundred loads and unloads, and disconnection during transfer without kernel errors. *Allowed on 2026-12-25. One hundred loads and unloads pass on both kernels in `tests/vm`, without a bridge. The rest needs it.*
- [ ] 3.2 Run the SPI loop at several speeds; verify data and record where it starts to fail.
- [ ] 3.3 Load it on the PC and repeat the basic loop; verify `dmesg` has no warnings.

## 4. Documentation

- [ ] 4.1 Write `kernel/ch347/README.md` with installation, removal, patches and origin; verify installation and removal by following it. *Written, not followed: it needs DKMS and the first load.*
