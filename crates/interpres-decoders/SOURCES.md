<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Where each decoder comes from

Every decoder is written from the documents below, and never from the code of sigrok, Wireshark or another program. A new decoder adds its document here in the same change.

| Module | Document |
|---|---|
| `can` | [SocketCAN](https://docs.kernel.org/networking/can.html), in the documentation of Linux: the frame structure, its flags and the error reports. The log lines are the text that `candump -l` writes. |
| `j1939` | [Introduction to J1939](https://kvaser.com/?p=1134), Kvaser: identifiers and multi-packet messages. [CAN Protokoll H50](https://dsp.hatz.com/images/docu-files/SPNFMI-CAN/H50_CAN-Protokoll.pdf), Hatz: DM1, DM2, lamps, requests and announcements. Each parameter of `base.toml` names its own document. |
| `isobus` | [Introduction to J1939](https://kvaser.com/?p=1134), Kvaser: the 64 bits of a name. [Name functions](https://www.isobus.net/isobus/nameFunction), ISO 11783 online data base: function numbers. |
| `modbus` | [Modbus Application Protocol V1.1b3 and Modbus over Serial Line V1.02](https://modbus.org/modbus-specifications), Modbus Organization. |
| `profiles` | Datasheets of the BME280 and the BMP280, Bosch Sensortec. |
| `speed` | None. It is an own method, based on how an asynchronous receiver samples bits. |

## Checks

- On 2026-12-23 the layout and the 20 function names of `isobus` were compared with the documents above. Until then they cited the source code of `AgIsoStack++` (MIT). Nothing had to change.
- The J1939 and ISO 11783 standards are sold by SAE and ISO. No text or table of theirs is here. Whether they limit publishing a decoder is a question for a lawyer, before `pc-906`.
