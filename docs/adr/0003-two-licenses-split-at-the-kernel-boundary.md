# 0003. Two licenses split at the kernel boundary

- Status: replaced by [0011](0011-the-tool-is-gpl-and-two-libraries-are-permissive.md)
- Date: 2026-12-22
- Decided by: Germán
- Source: PRD, "Licencias"

## Context

Kernel modules must be compatible with GPL-2.0-only. The sigrok decoders and Apache-2.0 dependencies need GPL-3.0 compatibility in user space.

## Decision

Everything loaded into the kernel is GPL-2.0-only. Everything in user space is GPL-3.0-or-later.

## Consequences

Code is never copied across the boundary. SPDX headers and `cargo deny` enforce the split.
