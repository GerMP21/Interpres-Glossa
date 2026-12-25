<!--
SPDX-FileCopyrightText: 2026 German Martinez
SPDX-License-Identifier: MIT OR Apache-2.0
-->

# Jobs with sensors

## EJ-05 A sensor that stopped sending

*Did the sensor of a weather station or of soil moisture die, or did its cable fail?* The owner of the station must authorize that you disconnect it.

**With I2C:**

1. Disconnect the sensor from the station and measure its supply. Connect it to the bridge with a short cable, as in [the wiring](../protocols/i2c.md#wiring).
2. Look for it:

   ```bash
   interpres-cli i2c scan mcp2221-0001/i2c
   ```

3. If it answers with the short cable but not with its own, the cable or its connectors are the suspects. If it answers with neither, the sensor is, or its supply.
4. With a [known chip](../chip-profiles.md), compare its values with a thermometer:

   ```bash
   interpres-cli i2c profile mcp2221-0001/i2c 0x76 bme280
   ```

**With RS-485:** listen as in [EJ-03](modbus.md#ej-03-a-plant-with-an-old-plc), first at the station and then next to the sensor. If the answer is only next to it, the cable is the suspect.

- **Tested:** the scan and the values of the BME280, with simulated chips.
- **Confirm on the equipment:** the voltage of the sensor, 3.3 V or 5 V, before connecting it. **5 V can destroy a sensor of 3.3 V.**
- "No device answered" does not prove that the sensor is dead. A wrong address, missing pull-up resistors or a long cable give the same.
