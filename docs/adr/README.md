# Architecture decision records

Decisions taken by Germán. The PRD and the MVP specification are Spanish PDFs in `docs/pdfs/`, which are not in Git. Open questions are in the [roadmap](../roadmap.md#open-decisions).

| ADR | Decision | Date |
|---|---|---|
| [0001](0001-one-rust-daemon-owns-the-hardware.md) | One Rust daemon owns the hardware | 2026-12-22 |
| [0002](0002-glossa-uses-gtk4-and-libadwaita.md) | Glossa uses GTK4 and libadwaita | 2026-12-22 |
| [0003](0003-two-licenses-split-at-the-kernel-boundary.md) | Two licenses split at the kernel boundary (replaced by 0011) | 2026-12-22 |
| [0004](0004-develop-on-the-pc-first-then-on-the-oneplus-6.md) | Develop on the PC first then on the OnePlus 6 | 2026-12-22 |
| [0005](0005-usb-bridges-supported-in-the-mvp.md) | USB bridges supported in the MVP (0017 adds one) | 2026-12-22 |
| [0006](0006-sessions-use-open-file-formats.md) | Sessions use open file formats | 2026-12-22 and 2026-12-23 |
| [0007](0007-the-logic-analyzer-is-the-only-exception-to-kernel-access.md) | The logic analyzer is the only exception to kernel access (0013 adds another) | 2026-12-23 |
| [0008](0008-machinery-buses-are-listen-only.md) | Machinery buses are listen only | 2026-12-22 |
| [0009](0009-paid-services-come-before-selling-the-product.md) | Paid services come before selling the product | 2026-12-23 |
| [0010](0010-modbus-reading-is-allowed-with-limits.md) | Modbus reading is allowed, with limits | 2026-12-23 |
| [0011](0011-the-tool-is-gpl-and-two-libraries-are-permissive.md) | The tool is GPL and two libraries are permissive (replaced by 0012) | 2026-12-23 |
| [0012](0012-our-code-is-permissive.md) | Our code is permissive (0016 adds an exception) | 2026-12-24 |
| [0013](0013-a-radio-receiver-is-the-second-exception-to-kernel-access.md) | A radio receiver is the second exception to kernel access | 2026-12-26 |
| [0014](0014-rtl-433-reads-the-sensors-of-the-radio-receiver.md) | `rtl_433` reads the sensors of the radio receiver | 2026-12-26 |
| [0015](0015-modbus-tcp-asks-instead-of-listening.md) | Modbus over the network asks instead of listening first | 2026-12-26 |
| [0016](0016-the-lora-reader-is-a-separate-gpl-program.md) | The LoRa reader is a separate GPL program | 2026-12-27 |
| [0017](0017-one-microcontroller-board-is-a-bridge.md) | One microcontroller board is a bridge | 2026-12-28 |
| [0018](0018-1-wire-goes-through-netlink.md) | 1-Wire goes through netlink | 2026-12-28 |

To add one, copy the structure of an existing record and use the next number. Do not rewrite an accepted record: add a new one that replaces it.
