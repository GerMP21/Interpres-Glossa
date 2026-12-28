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
| `current_loop` | Ohm's law, and the limits of the recommendation NE 43 of NAMUR. **That document is sold and was not read:** the numbers come from the pages of [Beckhoff](https://infosys.beckhoff.com/content/1033/el3182/4004665227.html), [Vaisala](https://docs.vaisala.com/r/M212411EN-B/en-US/GUID-E40476FD-D92F-4BE2-ABBD-CF64B0D2D65A) and [Analog Devices](https://ez.analog.com/ez-blogs/b/engineerzone-spotlight/posts/functional-safety-of-4-20ma-networks). The limit of an open loop is our own. |
| `j1939` | [Introduction to J1939](https://kvaser.com/?p=1134), Kvaser: identifiers and multi-packet messages. [CAN Protokoll H50](https://dsp.hatz.com/images/docu-files/SPNFMI-CAN/H50_CAN-Protokoll.pdf), Hatz: DM1, DM2, lamps, requests and announcements. Each parameter of `base.toml` names its own document. |
| `flash` | Table 8-1 of the datasheet of the [MC25VF128](https://onlinedocs.microchip.com/oxy/GUID-EF5727DA-42CC-4107-8984-4D8EAF42FF5D-en-US-1/GUID-0394DD94-818C-41EF-BD6C-0AB8FB863C2A.html), Microchip: every field of the parameters that JESD216 defines (SFDP). Datasheets of the [SST26VF064B](https://ww1.microchip.com/downloads/en/DeviceDoc/20005119G.pdf), Microchip, and of the [W25Q128JV](https://mm.digikey.com/Volume0/opasdata/d220001/medias/docus/7161/256_W25Q128JV.pdf) and [W25Q256JV](https://cdn.sparkfun.com/assets/c/2/9/2/6/W25Q256JV.pdf), Winbond: commands, identities and capacities. |
| `isobus` | [Introduction to J1939](https://kvaser.com/?p=1134), Kvaser: the 64 bits of a name. [Name functions](https://www.isobus.net/isobus/nameFunction), ISO 11783 online data base: function numbers. |
| `logic` | [UM10204](https://www.nxp.com/docs/en/user-guide/UM10204.pdf), the I2C specification of NXP: start, stop, acknowledgment and addresses of 7 and 10 bits. The four modes of SPI and the frame of an asynchronous port have no standard document: they are the usual ones, where the mode says the idle level and the edge of the clock, and a frame has a start bit, data from the lowest bit, parity and stop bits. |
| `modbus` | [Modbus Application Protocol V1.1b3 and Modbus over Serial Line V1.02](https://modbus.org/modbus-specifications), Modbus Organization. The messages of the network, from its *MODBUS Messaging on TCP/IP Implementation Guide* V1.0b. |
| `onewire` | Datasheet of the [DS18B20](https://cdn.sparkfun.com/datasheets/Sensors/Temp/DS18B20.pdf), Dallas Semiconductor: the 64 bits of the number, the CRC, the memory, the commands, the table of temperatures, the longest time of each measurement and the range. The text of a number is the one that Linux shows in `/sys/bus/w1/devices`. |
| `profiles` | Datasheets of the BME280 and the BMP280, Bosch Sensortec; the [INA219](https://www.ti.com/lit/ds/symlink/ina219.pdf) (SBOS448G) and the [ADS1115](https://www.ti.com/lit/ds/symlink/ads1115.pdf) (SBAS444E), Texas Instruments; the [SHT3x-DIS](https://sensirion.com/media/documents/213E6A3B/63A5A569/Datasheet_SHT3x_DIS.pdf), Sensirion; and the [DS3231](https://www.analog.com/media/en/technical-documentation/data-sheets/ds3231.pdf), Maxim. |
| `speed` | None. It is an own method, based on how an asynchronous receiver samples bits. |

## Checks

- On 2026-12-23 the layout and the 20 function names of `isobus` were compared with the documents above. Until then they cited the source code of `AgIsoStack++` (MIT). Nothing had to change.
- The J1939 and ISO 11783 standards are sold by SAE and ISO. No text or table of theirs is here. Whether they limit publishing a decoder is a question for a lawyer, before `pc-906`.
