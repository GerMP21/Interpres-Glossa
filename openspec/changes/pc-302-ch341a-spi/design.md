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

It runs only for children of the permitted USB device. The daemon does not write to sysfs. The rule sets `driver_override`, asks the bus to look for a driver again and loads `spidev`, so it works whether the module was loaded or not, and without a shell.

### Limits read in the driver

Read in Linux 6.18 and 7.3:

- Its clock idles low and it ignores the phase, so only mode 0 is declared, although it accepts mode 1.
- It cannot change the clock.
- It moves 31 bytes at most in each segment, and silently cuts longer ones. In Linux 6.18, 31 bytes also write one byte out of its buffer. Interpres uses segments of 30.
- With the alignment of `spidev`, 960 bytes fit in one message with CS active.

### The measurement is confirmed in each request

`signals_checked` works like the confirmation for memories: without it, nothing is sent and the answer explains what to measure.

### Do not block CH347

If this change is skipped, `pc-303` continues after `pc-301` with no modification.

## Risks / Trade-offs

- [5 V damages a 3.3 V flash] → Mandatory measurement with a multimeter in the guide and a visible warning.
