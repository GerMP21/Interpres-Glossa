# Tasks

## 1. Rules

- [ ] 1.1 Create the bridge table and generate the rules; verify with `udevadm verify` and a test comparing table and file.
- [ ] 1.2 Load `i2c-dev`; verify the `modules-load.d` file is valid; the kernel check is in `pc-900`.

## 2. Validation

- [ ] 2.1 Implement the USB parent lookup in sysfs; verify with sample trees for MCP2221, CP2112, i801 and i915.
- [ ] 2.2 Isolate the `sim` feature; verify the release binary rejects every simulator.

## 3. Safety

- [ ] 3.1 Automate PRU-23 in Docker with sample device trees, leave the real udev check for `pc-900`, add a read-only check for this PC that inspects permissions without transferring data on internal buses.
