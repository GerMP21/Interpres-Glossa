<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Glossary

| Word | Meaning |
|---|---|
| **Acknowledge (ACK)** | The signal with which a receiver says "I got it". On CAN, Interpres does not even send that. |
| **Adapter, bridge** | The small USB device between the computer and the circuit |
| **Address** | The number of a device on a bus that several share |
| **Baud** | The speed of a serial port. Both sides must use the same |
| **Bus** | Wires that several devices share, with rules to speak. In Interpres, also each function of an adapter, such as `mcp2221-0001/i2c` |
| **CAN** | The bus of vehicles and machinery |
| **CRC** | A number that shows whether a message arrived damaged |
| **DM1** | The J1939 message with the active faults |
| **FMI** | In J1939, what is wrong: too high, too low, disconnected |
| **Frame** | One complete message of a bus |
| **Gain** | How much a radio receiver amplifies. Levels with different gains cannot be compared |
| **Galvanic isolation** | There is no electrical path between both sides of the adapter |
| **GND, ground** | The common reference of two circuits. Without it, nothing works |
| **GPIO** | A pin that a program can read, or set high or low |
| **I2C** | A bus of two wires for chips on a board |
| **ISOBUS** | The network between a tractor and its implements, over CAN |
| **J1939** | The language of trucks and heavy machinery, over CAN |
| **JEDEC ID** | The numbers with which a flash memory says what it is |
| **Listen-only** | A mode of the CAN controller in which it transmits nothing |
| **Loop of 4 to 20 mA** | Two wires where a sensor says its value with a current. With 0 mA, something is disconnected |
| **LoRa** | A way of sending little data by radio, very far and with little power |
| **Master** | On Modbus or I2C, the one that asks. An RS-485 network must have only one |
| **Meshtastic** | A free firmware with which LoRa boards form a network and repeat the messages of each other. It is a trademark of Meshtastic LLC, which has no relation to this project |
| **Modbus TCP** | The same questions and answers, over a network cable or WiFi |
| **Modbus RTU** | The language of many PLCs, inverters and meters, over RS-485 |
| **Node** | Each board of a mesh |
| **PGN** | In J1939, the number of a message |
| **polkit** | The service of Linux that asks for your password for a certain action |
| **Pull-up** | A resistor that keeps a line high when nobody uses it. I2C needs two |
| **Register** | A numbered place in a chip or device, where a value is |
| **`rtl_433`** | The separate program that understands radio sensors |
| **RTL-SDR** | A cheap radio receiver for USB, made from a television one. It cannot transmit |
| **RS-232** | A serial port with positive and negative voltages. It destroys TTL inputs |
| **RS-485** | A pair of wires for long distances and several devices |
| **Session** | The folder where Interpres records a job |
| **SHA-256** | A code that changes if one byte of a file changes |
| **Spectrum** | How strong the radio is at each frequency of a range |
| **SPI** | A bus of four wires for fast chips, such as flash memories |
| **SPN** | In J1939, the number of what is measured, such as 110 for the temperature of the coolant |
| **Sweep** | One pass of the receiver over the whole range |
| **Termination** | The resistor of 120 Ω at each end of a CAN or RS-485 bus. There must be two, not three |
| **TTL** | A serial port with the voltage of the board: 0 V to 3.3 V or 5 V |
| **Tuner** | The chip of a radio receiver that decides which frequencies it reaches |
| **UART** | The circuit of a serial port |
| **`unmeasured`** | Nobody has measured it with an instrument |
