# Design

## Context

The I2C node of a HID bridge has no vendor of its own, so the check must walk up sysfs to the USB device. On this PC `i2c-dev` creates no nodes until it is loaded.

## Goals / Non-Goals

**Goals:**

- Permissions and validation use the same bridge table.

**Non-Goals:**

- Letting a client add arbitrary bridges.

## Decisions

### Generate rules from one table

A Rust table produces both the udev file and the validation. Maintaining both by hand was rejected because they would drift.

### Use a system group, not the logged-in user

Rules set `GROUP="interpres"` and `MODE="0660"` without `uaccess`, so clients cannot bypass the daemon.

### Separate `sim` feature

It enables fake buses, pseudoterminals and, from `pc-900`, `i2c-stub`, `gpio-sim` and `vcan`, only in tests. Release checks assert that it is off.

## Risks / Trade-offs

- [Generic serial cables share identifiers with other equipment] → The user must select the port; the daemon never opens one by itself.
- [Another system rule changes permissions] → The daemon's own check remains as a barrier.
