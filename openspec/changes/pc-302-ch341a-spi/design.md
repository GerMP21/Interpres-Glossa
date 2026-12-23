# Design

## Context

`spi-ch341` was verified in kernel 7.3.9 with alias 1a86:5512. According to the research it needs `driver_override` and supports one mode. The decision to include it in the MVP is still Germán's.

## Goals / Non-Goals

**Goals:**

- Validate the SPI path without depending on an external module.

**Non-Goals:**

- Using its UART mode or adding I2C, which the kernel does not provide.

## Decisions

### Udev rule for `driver_override`

It runs only for children of the permitted USB device. The daemon does not write to sysfs.

### Do not block CH347

If this change is skipped, `pc-303` continues after `pc-301` with no modification.

## Risks / Trade-offs

- [5 V damages a 3.3 V flash] → Mandatory measurement with a multimeter in the guide and a visible warning.
