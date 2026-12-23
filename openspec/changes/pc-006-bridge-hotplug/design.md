# Design

## Context

`/dev/i2c-N` numbers change on reconnect, and one bridge creates nodes in several subsystems at different moments.

## Goals / Non-Goals

**Goals:**

- Present a bridge as one unit instead of loose nodes.

**Non-Goals:**

- Opening buses or measuring speeds.

## Decisions

### Group by parent USB device

I2C, GPIO, IIO and tty nodes join the same bridge. Each late bus emits a change; there is no fixed wait.

### Subscribe before enumerating

Listen first, then scan existing devices and discard duplicates, so nothing is missed at startup.

### Notices only trigger a new scan

The daemon listens to udev's netlink group without `libudev`. It ignores the content of each notice and reads sysfs again, so lost or forged notices cannot produce a false list. Udev announces a device after setting its permissions.

### Limits carry their source

Each limit says whether it comes from the driver, a datasheet or a measurement.

## Risks / Trade-offs

- [Factory-duplicated serial numbers] → Combine serial and port when they conflict.
