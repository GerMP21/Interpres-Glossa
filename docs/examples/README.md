<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Examples of jobs

Jobs that the tool is made for. Each one says what was tested and what you must confirm.

- **None of them has been done on real equipment yet.** The commands were tested with simulated devices and recordings, not with the equipment that each example names.
- What a kind of equipment "usually" speaks is a generalization. Confirm the protocol, the voltage and the connector in its manual.
- **The owner must authorize every job in writing**, also when you only listen. Read [Safety with machinery](../safety.md) first.

| Example | Job | Uses |
|---|---|---|
| [EJ-01](can.md#ej-01-a-harvester-with-a-fault) | A harvester with a fault | CAN, J1939 |
| [EJ-02](memories.md#ej-02-a-router-that-does-not-start) | A router that does not start | UART, SPI |
| [EJ-03](modbus.md#ej-03-a-plant-with-an-old-plc) | A plant with an old PLC | Modbus |
| [EJ-04](can.md#ej-04-a-tractor-and-a-planter-that-do-not-understand-each-other) | A tractor and a planter that do not understand each other | ISOBUS |
| [EJ-05](sensors.md#ej-05-a-sensor-that-stopped-sending) | A sensor that stopped sending | I2C, RS-485 |
| [EJ-06](modbus.md#ej-06-a-milk-cooling-tank) | A milk cooling tank | Modbus |
| [EJ-07](modbus.md#ej-07-a-pivot-that-stops-at-night) | A pivot that stops at night | Modbus, UART |
| [EJ-08](modbus.md#ej-08-the-pumps-of-a-building) | The pumps of a building | Modbus, UART |
| [EJ-09](modbus.md#ej-09-the-sensors-of-an-air-conditioning-system) | The sensors of an air conditioning system | Modbus |
| [EJ-10](can.md#ej-10-a-car-with-an-electrical-fault) | A car with an electrical fault | CAN |
| [EJ-11](memories.md#ej-11-a-lock-or-a-camera) | A lock or a camera | UART, SPI |

Every job starts and ends in the same way:

```bash
interpres-cli session open "Harvester, does not start"
# ...the job...
interpres-cli session close
interpres-cli session list                      # shows its identifier
interpres-cli session report 20261225-093000    # for the client
interpres-cli session export 20261225-093000    # everything, in one file
```
