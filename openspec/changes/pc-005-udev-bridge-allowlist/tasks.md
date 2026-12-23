# Tasks

## 1. Rules

- [ ] 1.1 Create the bridge table and generate the rules; verify with `udevadm verify` and a test comparing table and file.
- [ ] 1.2 Load `i2c-dev`; verify in the VM that the node exists once the service starts.

## 2. Validation

- [ ] 2.1 Implement the USB parent lookup in sysfs; verify with sample trees for MCP2221, CP2112, i801 and i915.
- [ ] 2.2 Isolate the `sim` feature; verify the release binary rejects every simulator.

## 3. Safety

- [ ] 3.1 Automate PRU-23 in the VM and add a read-only check for this PC that inspects permissions without transferring data on internal buses.
