# 0011. The tool is GPL and two libraries are permissive

- Status: replaced by [0012](0012-our-code-is-permissive.md)
- Date: 2026-12-23
- Decided by: Germán
- Source: PRD, "Licencias"; "Licencias para Interpres y Glossa: GPL, MIT o mixta"; replaces [0003](0003-two-licenses-split-at-the-kernel-boundary.md)

## Context

The GPL prevents closed copies of the tool, but it also keeps away manufacturers, firmware and Rust projects that would use its decoders or connect to the daemon.

## Decision

| Part | License |
|---|---|
| Interpres, Glossa and the CLI | GPL-3.0-or-later |
| Decoders and client library | MIT OR Apache-2.0 |
| Code loaded into the kernel | GPL-2.0-only; new drivers of our own can be GPL-2.0-only OR MIT |
| Session format specification | CC-BY-4.0 |
| Sample captures and sessions | CC0-1.0 |

Contributions use the DCO, without a CLA. There is no commercial license for now.

## Consequences

The two libraries are written only from specifications, never from the code of sigrok or Wireshark, and depend on nothing under the GPL, including the rest of this workspace. sigrok's decoders can only be used inside Interpres. Code still never crosses between the kernel and the tool; what both need is MIT. The license of the rest of the documentation is open.
