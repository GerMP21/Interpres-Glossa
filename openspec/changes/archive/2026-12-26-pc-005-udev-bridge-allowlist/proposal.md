# Proposal

## Why

This PC has eight internal I2C buses (i801 SMBus, Synopsys and i915 video), and the phone has battery and charger buses. A wrong write there can damage the device, so the daemon should not even have permission to open them.

## What Changes

- Udev rules granting the `interpres` user access only to known USB bridges.
- A second check of USB origin inside the daemon.
- `i2c-dev` loaded when the service starts.
- The PRU-23 safety test.

## Capabilities

### New Capabilities

- `device-access-policy`: Restricts Interpres to recognized USB bridges and keeps the internal buses of the PC and phone out of its reach.

### Modified Capabilities

None.

## Impact

- Adds rules in `packaging/udev/`, a dependency of the systemd unit and a validation module in the daemon.
- Depends on: pc-003
- PRD references: SEG-02, SEG-21, PRU-23
