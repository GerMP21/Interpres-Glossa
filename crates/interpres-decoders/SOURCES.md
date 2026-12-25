<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Where each decoder comes from

Every decoder is written from the documents below, and never from the code of sigrok, Wireshark or another program. A new decoder adds its document here in the same change.

| Module | Document |
|---|---|
| `ble` | [Assigned Numbers](https://www.bluetooth.com/specifications/assigned-numbers/), Bluetooth SIG: the numbers and names of services and characteristics, and the base that short UUIDs share. |
| `can` | [SocketCAN](https://docs.kernel.org/networking/can.html), in the documentation of Linux: the frame structure, its flags and the error reports. The log lines are the text that `candump -l` writes. |
| `j1939` | [Introduction to J1939](https://kvaser.com/?p=1134), Kvaser: identifiers and multi-packet messages. [CAN Protokoll H50](https://dsp.hatz.com/images/docu-files/SPNFMI-CAN/H50_CAN-Protokoll.pdf), Hatz: DM1, DM2, lamps, requests and announcements. Each parameter of `base.toml` names its own document. |
| `flash` | Table 8-1 of the datasheet of the [MC25VF128](https://onlinedocs.microchip.com/oxy/GUID-EF5727DA-42CC-4107-8984-4D8EAF42FF5D-en-US-1/GUID-0394DD94-818C-41EF-BD6C-0AB8FB863C2A.html), Microchip: every field of the parameters that JESD216 defines (SFDP). Datasheets of the [SST26VF064B](https://ww1.microchip.com/downloads/en/DeviceDoc/20005119G.pdf), Microchip, and of the [W25Q128JV](https://mm.digikey.com/Volume0/opasdata/d220001/medias/docus/7161/256_W25Q128JV.pdf) and [W25Q256JV](https://cdn.sparkfun.com/assets/c/2/9/2/6/W25Q256JV.pdf), Winbond: commands, identities and capacities. |
| `isobus` | [Introduction to J1939](https://kvaser.com/?p=1134), Kvaser: the 64 bits of a name. [Name functions](https://www.isobus.net/isobus/nameFunction), ISO 11783 online data base: function numbers. |
| `logic` | [UM10204](https://www.nxp.com/docs/en/user-guide/UM10204.pdf), the I2C specification of NXP: start, stop, acknowledgment and addresses of 7 and 10 bits. The four modes of SPI and the frame of an asynchronous port have no standard document: they are the usual ones, where the mode says the idle level and the edge of the clock, and a frame has a start bit, data from the lowest bit, parity and stop bits. |
| `modbus` | [Modbus Application Protocol V1.1b3 and Modbus over Serial Line V1.02](https://modbus.org/modbus-specifications), Modbus Organization. |
| `profiles` | Datasheets of the BME280 and the BMP280, Bosch Sensortec. |
| `speed` | None. It is an own method, based on how an asynchronous receiver samples bits. |

## Checks

- On 2026-12-23 the layout and the 20 function names of `isobus` were compared with the documents above. Until then they cited the source code of `AgIsoStack++` (MIT). Nothing had to change.
- The J1939 and ISO 11783 standards are sold by SAE and ISO. No text or table of theirs is here. Whether they limit publishing a decoder is a question for a lawyer, before `pc-906`.
