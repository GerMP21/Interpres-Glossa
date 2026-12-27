# 0013. A radio receiver is the second exception to kernel access

- Status: accepted
- Date: 2026-12-26
- Decided by: Germán
- Source: the change `pc-508-radio-spectrum`. It adds an exception to [0007](0007-the-logic-analyzer-is-the-only-exception-to-kernel-access.md), whose decision about the analyzer stays.

## Context

An RTL-SDR is a television receiver that can measure any frequency that its tuner reaches. The driver that the kernel has for it only serves television. The programs of the package `rtl-sdr` use its USB device from user space.

## Decision

The radio spectrum uses `rtl_test` and `rtl_power`, as separate programs, with the same limits as the analyzer: a fixed path, an empty environment, no capabilities, arguments that no user writes, and a process that never outlives its capture. The flag `radio_spectrum` turns it on, and it is off by default.

It only receives. The option of those programs that powers an antenna is not used anywhere.

## Consequences

- The receiver has its own udev rule, for two identifiers and never for the whole manufacturer.
- Those programs are GPL. They are never linked nor included.
- The analyzer and this receiver are the only two exceptions. Another one needs its own record.
