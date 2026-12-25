<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: GPL-2.0-only
-->

# Kernel of the OnePlus 6

What Interpres needs from the kernel of the phone, for our own package. **No whole kernel was built with it yet.** On 2026-12-25, with the source of 7.3.7 of the request below, the tools of the kernel accepted every option, and each driver and the modules of `kernel/ch347` compiled for arm64 with clang.

> **Do not send anything from this directory to Nura.** [Its policy](https://docs.nura.eco/policies-and-processes/development/ai-policy.html), read on 2026-12-25, forbids contributions made fully or in part with generative AI, and these files were. If Germán wants to ask Nura for these options, he has to write the change and its text himself, from his own reading of the kernel and of the PRD.

| File | For |
|---|---|
| `interpres.config` | The options that are missing |
| `check-config FILE` | Says which ones a configuration lacks, such as `/proc/config.gz` of the phone |

## What Nura has now

Read in its repository on 2026-12-25.

| | Edge, `v26.12` and `v26.06` | [Open request 10190](https://gitlab.nura.eco/nura/pmaports/-/merge_requests/10190) |
|---|---|---|
| Version | 7.1-rc1, of 2026-05-08 | 7.3.7, of 2026-12-25 |
| USB port | Fixed as a device. **No bridge can work.** | Can change its role; gives no 5 V |
| MCP2221, CP2112, NFC | On | On |
| CAN, `gs_usb`, CH341, PL2303, MaxLinear, LIRC | Off | Off |
| Compiler | clang | clang |

The PRD read the configuration of 6.11, where the MCP2221, the CP2112 and the NFC chip were also missing.

## Modules have to be built with the kernel

Both configurations have `LOCK_DOWN_KERNEL_FORCE_INTEGRITY`, on since 2026-07-14. A kernel like that refuses modules that are not signed, also for root, and the option cannot be turned off when it starts. The key is made during the build and thrown away. So a module of the CH347 in its own package **would never load**: it has to be compiled inside our kernel package.
