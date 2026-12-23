# 0007. The logic analyzer is the only exception to kernel access

- Status: accepted
- Date: 2026-12-23
- Decided by: Germán
- Source: PRD, note on the logic analyzer after RF-24

## Context

sigrok drives FX2 analyzers over USB from user space, without a kernel driver.

## Decision

The logic analyzer stays in the MVP as a declared exception to kernel-only access.

## Consequences

It needs its own udev rule, and the documentation must name it as the exception.
