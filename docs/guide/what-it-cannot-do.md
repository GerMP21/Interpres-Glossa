<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# What it cannot do, and why

## On purpose

These are safety rules, not missing work. No setting changes them.

| It cannot | Why |
|---|---|
| Send anything on CAN, J1939 or ISOBUS | A wrong frame can move a machine. The code to send does not exist. |
| Clear the faults of a machine, or ask for a parameter | Both need to send |
| Write with Modbus | A register can start a pump. Only the functions 01 to 04 exist, which read. |
| Erase or program a flash memory | A mistake leaves the equipment dead |
| Transmit by radio, or give voltage to an antenna | It only receives. The voltage can damage another antenna |
| Write to a Bluetooth device, or pair with it | It only looks. Receiving notifications does change one setting of the device, and it says so. |
| Use the internal buses of the computer | They have the battery, the screen and the memory modules |
| Repeat a write by itself | After a timeout nobody knows whether it happened, and twice can be worse |
| Write without recording it | The record is what you show later |
| Be operated from the network | Whoever is next to the equipment operates it |

## Because the hardware does not allow it

- **A USB cable alone has no I2C, SPI, GPIO or CAN.** Those need an adapter. See [with only a USB cable](with-a-usb-cable.md).
- **It cannot tell you the voltage of a circuit** before you connect it. Use a multimeter.
- **It cannot tell whether an adapter is isolated**, or whether it is RS-232 or TTL. Both look the same through USB.
- **It does not announce edges of a GPIO line.** The known bridges cannot do it, so it reads the line periodically and says that short changes are lost.
- **SPI does not say whether a chip is there.** Only an answer that you recognize does.
- **A radio spectrum has no exact levels.** They are relative, and no signal observed does not mean that nothing transmits. See [what the levels say](../protocols/radio.md#what-the-levels-say).
- **Circuits of 1.8 V are not supported.** Interpres works with 3.3 V and 5 V.

## Because it is not a diagnosis

- "No response observed" is not "broken". The cause can be the address, the supply, the cable or the device.
- No faults observed does not mean that a machine is well.
- The report shows what was recorded. The conclusion is yours, and you sign it.

## Not yet

These are outside the first version:

- CAN FD, OBD-II, LIN, Modbus TCP and BACnet.
- 1-Wire, QSPI, JTAG, SWD, I2S, DMX512, SDI-12 and 4-20 mA loops.
- I2C or SPI with an FT232H. Only its serial port works.
- Decoding radio: sensors of 433 MHz, LoRa, voice or others. The [spectrum](../protocols/radio.md) only shows that something transmits.
- Windows, macOS, Android and iPhone.
- Packages to download. For now you [compile them](../installation-pc.md).

A phone with Linux, the OnePlus 6, is planned. [Its page](../installation-phone.md) says what is missing.
